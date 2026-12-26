//! Compare two explicit exports without executing the app or opening a store.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use frick_protocol::{
    FrickSchema, compare_schema_compatibility,
    schema::{FieldDef, ObjectDef},
    validate_schema,
};
use frick_schema::{FrickLintSeverity, lint_schema_change};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs};

pub(crate) fn load(path: &str, role: &str) -> Result<FrickSchema, CliError> {
    let invalid = || {
        CliError::failure_with(
            "migrate.snapshot",
            "Expected a valid schema export (regular file up to 16 MiB)",
            json!({"field":role}),
        )
    };
    let meta = fs::symlink_metadata(path).map_err(|_| invalid())?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return Err(invalid());
    }
    let schema: FrickSchema =
        serde_json::from_slice(&fs::read(path).map_err(|_| invalid())?).map_err(|_| invalid())?;
    validate_schema(&schema).map_err(|_| invalid())?;
    Ok(schema)
}

fn fields(object: Option<&ObjectDef>) -> BTreeMap<i64, &FieldDef> {
    object
        .into_iter()
        .flat_map(|o| &o.fields)
        .map(|f| (f.id, f))
        .collect()
}

fn object_change(before: Option<&ObjectDef>, after: Option<&ObjectDef>) -> Value {
    let old = fields(before);
    let new = fields(after);
    let added: Vec<_> = new.values().filter(|f| !old.contains_key(&f.id)).collect();
    let removed: Vec<_> = old.values().filter(|f| !new.contains_key(&f.id)).collect();
    let changed: Vec<_> = new
        .values()
        .filter_map(|f| {
            let from = old.get(&f.id)?;
            (from != f).then(|| json!({"before":from,"after":f}))
        })
        .collect();
    let loss = after.is_none()
        || !removed.is_empty()
        || !changed.is_empty()
        || before.zip(after).is_some_and(|(a, b)| a.name != b.name);
    let backfill = before.is_some()
        && (added.iter().any(|f| f.required)
            || new
                .values()
                .any(|f| f.required && old.get(&f.id).is_some_and(|p| !p.required)));
    json!({"id":before.or(after).map(|o|o.id),
        "before":before.map(|o|&o.name), "after":after.map(|o|&o.name),
        "added":added,"removed":removed,"changed":changed,
        "indexesChanged":before.map(|o| &o.indexes)!=after.map(|o| &o.indexes),
        "mergePolicyChanged":before.and_then(|o|o.merge_policy)!=after.and_then(|o|o.merge_policy),
        "potentialDataLoss":loss,"backfillRequired":backfill})
}

pub(crate) fn report(previous: &FrickSchema, candidate: &FrickSchema) -> Value {
    let mut pairs = BTreeMap::new();
    for obj in &previous.objects {
        pairs.insert(obj.id, (Some(obj), None));
    }
    for obj in &candidate.objects {
        pairs.entry(obj.id).or_default().1 = Some(obj);
    }
    let affected: Vec<_> = pairs
        .into_values()
        .filter(|(a, b)| a != b)
        .map(|(a, b)| object_change(a, b))
        .collect();
    let loss = affected.iter().any(|obj| obj["potentialDataLoss"] == true);
    let backfill = affected.iter().any(|obj| obj["backfillRequired"] == true);
    let lint = lint_schema_change(candidate, previous);
    let old_client = compare_schema_compatibility(previous, candidate);
    let new_client = compare_schema_compatibility(candidate, previous);
    let reuse = previous != candidate && previous.hash == candidate.hash;
    let risk = if lint.breaking_count > 0
        || !old_client.compatible
        || !new_client.compatible
        || previous.protocol_version != candidate.protocol_version
        || backfill
    {
        "breaking"
    } else if previous == candidate {
        "unchanged"
    } else if reuse
        || loss
        || affected.is_empty()
        || lint
            .findings
            .iter()
            .any(|f| f.severity == FrickLintSeverity::Warn)
        || affected.iter().any(|o| {
            !o["before"].is_null()
                && (o["indexesChanged"] == true || o["mergePolicyChanged"] == true)
        })
        || previous.streams != candidate.streams
        || previous.events != candidate.events
        || previous.presences != candidate.presences
        || previous.signals != candidate.signals
        || previous.blobs != candidate.blobs
        || previous.jobs != candidate.jobs
        || previous.projections != candidate.projections
    {
        "review"
    } else {
        "additive"
    };
    let payload = serde_json::to_vec(&("frick.migrate.preview.v1", previous, candidate))
        .expect("serializable schemas");
    json!({"ok":true,"command":"migrate preview","planDigest":format!("{:x}",Sha256::digest(payload)),
         "risk":risk,"potentialDataLoss":loss,"backfillRequired":backfill,"identityReused":reuse,
         "affectedObjects":affected,"previousClient":old_client,"candidateClient":new_client,
         "breakingCount":lint.breaking_count,"findings":lint.findings,
         "filesWritten":false,"storeInspected":false})
}

pub(super) fn preview(parsed: &ParsedArgs, out: &mut Output<'_>) -> Result<i32, CliError> {
    let snapshot = |role: &str| {
        load(
            parsed
                .flag_str(role)
                .ok_or_else(|| CliError::usage(format!("Expected --{role} <schema.json>")))?,
            role,
        )
    };
    out.emit(&report(&snapshot("against")?, &snapshot("candidate")?));
    Ok(EXIT_OK)
}
