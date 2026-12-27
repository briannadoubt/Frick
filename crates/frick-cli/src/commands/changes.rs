//! Transform the marked Rust expression only. Generation and tests run in a staging tree.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use frick_protocol::FrickSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::Path,
    process::Command,
};
use syn::{Expr, ExprLit, Lit};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    #[serde(default)]
    objects: Vec<Object>,
    #[serde(default)]
    streams: Vec<Stream>,
    #[serde(default)]
    jobs: Vec<Job>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stream {
    name: String,
    key: Field,
    events: Vec<Event>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    name: String,
    fields: Vec<Field>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Job {
    name: String,
    fields: Vec<Field>,
    interval_ms: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    name: String,
    policy: Option<String>,
    #[serde(default)]
    extend: bool,
    fields: Vec<Field>,
    #[serde(default)]
    indexes: BTreeMap<String, Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    name: String,
    kind: String,
    #[serde(default)]
    required: bool,
    target: Option<String>,
    default: Option<Value>,
}

fn invalid() -> CliError {
    CliError::refused(
        "Invalid or ambiguous schema change. Check markers, identifiers, policies, field types, defaults, indexes and references.",
    )
}
fn io(_: std::io::Error) -> CliError {
    CliError::failure("change.io", "Cannot stage trusted app inputs")
}
fn ident(s: &str, upper: bool) -> bool {
    s.len() <= 64
        && s.bytes().next().is_some_and(|c| {
            if upper {
                c.is_ascii_uppercase()
            } else {
                c.is_ascii_lowercase()
            }
        })
        && s.bytes().all(|c| c.is_ascii_alphanumeric())
        && syn::parse_str::<syn::Ident>(s).is_ok()
}

fn field_code(f: &Field, id: i64, types: &BTreeSet<&str>) -> Result<String, CliError> {
    let kind = &f.kind;
    if !ident(&f.name, false)
        || matches!(f.name.as_str(), "id" | "ownerUserId" | "ownerId")
        || (kind == "ref") != f.target.is_some()
    {
        return Err(invalid());
    }
    let mut call = match kind.as_str() {
        "ref" => {
            let target = f
                .target
                .as_deref()
                .filter(|t| types.contains(*t))
                .ok_or_else(invalid)?;
            format!("field::ref_({:?}, {id}, {target:?})", f.name)
        }
        "string" | "timestamp" | "int" | "bytes" | "bool" | "json" => {
            format!("field::{kind}({:?}, {id})", f.name)
        }
        _ => return Err(invalid()),
    };
    if let Some(value) = &f.default {
        let valid = match kind.as_str() {
            "string" => value.is_string(),
            "bool" => value.is_boolean(),
            "int" | "timestamp" => value.is_i64(),
            _ => false,
        };
        if !valid {
            return Err(invalid());
        }
    }
    if f.required {
        call.push_str(".required()");
    }
    Ok(format!(".field({call})"))
}

fn object_code(
    obj: &Object,
    schema: &FrickSchema,
    types: &BTreeSet<&str>,
) -> Result<String, CliError> {
    let old = schema.objects.iter().find(|o| o.name == obj.name);
    if old.is_some() != obj.extend || obj.fields.is_empty() || !ident(&obj.name, true) {
        return Err(invalid());
    }
    let mut names = BTreeSet::new();
    let mut field_id = 0;
    let mut index_id = 0;
    let mut code = String::new();
    if let Some(old) = old {
        if obj.policy.is_some() || obj.fields.iter().any(|f| f.required) {
            return Err(invalid());
        }
        for field in &old.fields {
            names.insert(field.name.as_str());
            field_id = field_id.max(field.id);
        }
        index_id = old.indexes.iter().map(|i| i.id).max().unwrap_or(0);
    } else {
        match obj.policy.as_deref() {
            Some("owner") => {
                field_id = 1;
                names.insert("ownerUserId");
                code.push_str(".field(field::string(\"ownerUserId\", 1).required())");
            }
            Some("tenant") => {}
            _ => return Err(invalid()),
        }
    }
    for f in &obj.fields {
        if !names.insert(&f.name) {
            return Err(invalid());
        }
        field_id = field_id.checked_add(1).ok_or_else(invalid)?;
        code += &field_code(f, field_id, types)?;
    }
    for (name, fields) in &obj.indexes {
        if !ident(name, false)
            || fields.is_empty()
            || fields.iter().any(|f| !names.contains(f.as_str()))
            || fields.iter().collect::<BTreeSet<_>>().len() != fields.len()
            || old.is_some_and(|o| o.indexes.iter().any(|i| i.name == *name))
        {
            return Err(invalid());
        }
        index_id = index_id.checked_add(1).ok_or_else(invalid)?;
        write!(code, ".index({name:?}, {index_id}, {fields:?})").unwrap();
    }
    Ok(code)
}

fn payload(fields: &[Field], types: &BTreeSet<&str>) -> Result<String, CliError> {
    let mut names = BTreeSet::new();
    let mut code = String::new();
    for (i, f) in fields.iter().enumerate() {
        if f.default.is_some() || !names.insert(&f.name) {
            return Err(invalid());
        }
        code += &field_code(f, i64::try_from(i + 1).map_err(|_| invalid())?, types)?;
    }
    Ok(code)
}

fn runtime_code(
    batch: &Batch,
    schema: &FrickSchema,
    types: &BTreeSet<&str>,
) -> Result<String, CliError> {
    let mut names: BTreeSet<_> = types
        .iter()
        .copied()
        .chain(schema.events.iter().map(|e| e.name.as_str()))
        .chain(schema.streams.iter().map(|e| e.name.as_str()))
        .chain(schema.jobs.iter().map(|e| e.name.as_str()))
        .collect();
    let mut stream_id = schema.streams.iter().map(|s| s.id).max().unwrap_or(0);
    let mut event_id = schema.events.iter().map(|s| s.id).max().unwrap_or(0);
    let mut job_id = schema.jobs.iter().map(|s| s.id).max().unwrap_or(0);
    let mut code = String::new();
    for stream in &batch.streams {
        if !ident(&stream.name, true)
            || !names.insert(&stream.name)
            || stream.events.is_empty()
            || !stream.key.required
            || stream.key.default.is_some()
        {
            return Err(invalid());
        }
        stream_id = stream_id.checked_add(1).ok_or_else(invalid)?;
        let key = field_code(&stream.key, 1, types)?.replacen(".field(", ".key_field(", 1);
        let mut links = String::new();
        for event in &stream.events {
            if !ident(&event.name, true) || !names.insert(&event.name) {
                return Err(invalid());
            }
            event_id = event_id.checked_add(1).ok_or_else(invalid)?;
            write!(
                code,
                ".event({:?}, {event_id}, |o| o{})\n        ",
                event.name,
                payload(&event.fields, types)?
            )
            .unwrap();
            write!(links, ".event({:?})", event.name).unwrap();
        }
        write!(
            code,
            ".stream({:?}, {stream_id}, |o| o{key}{links})\n        ",
            stream.name
        )
        .unwrap();
    }
    for job in &batch.jobs {
        if !ident(&job.name, true) || !names.insert(&job.name) || job.interval_ms < 60_000 {
            return Err(invalid());
        }
        job_id = job_id.checked_add(1).ok_or_else(invalid)?;
        write!(
            code,
            ".job({:?}, {job_id}, |o| o{})\n        ",
            job.name,
            payload(&job.fields, types)?
        )
        .unwrap();
    }
    Ok(code)
}

fn workers(jobs: &[Job]) -> String {
    let mut code = String::from("use std::sync::Arc;\nuse frick_server::jobs::*;\n");
    for job in jobs {
        code += &include_str!("../starter/job.rs.in")
            .replace("JOBNAME", &job.name)
            .replace("INTERVAL", &job.interval_ms.to_string());
    }
    code
}

fn transform(
    source: &str,
    schema: &FrickSchema,
    batch: &Batch,
    hash: &str,
) -> Result<String, CliError> {
    let (before, body, after) = marked(source)?;
    if batch.objects.is_empty() && batch.streams.is_empty() && batch.jobs.is_empty() {
        return Err(invalid());
    }
    let expression: syn::Expr = syn::parse_str(body).map_err(|_| invalid())?;
    let mut cursor = &expression;
    let mut closures = BTreeMap::new();
    let mut changes = vec![];
    let mut seen = BTreeSet::new();
    let mut insertion = None;
    while let Expr::MethodCall(call) = cursor {
        let method = call.method.to_string();
        if matches!(method.as_str(), "build" | "hash" | "revision") && !seen.insert(method.clone())
        {
            return Err(invalid());
        }
        let close = call.paren_token.span.close().byte_range().start;
        if method == "build" {
            insertion = Some(call.dot_token.spans[0].byte_range().start);
        }
        if method == "object" {
            let Some(Expr::Lit(ExprLit {
                lit: Lit::Str(name),
                ..
            })) = call.args.first()
            else {
                return Err(invalid());
            };
            let Some(Expr::Closure(c)) = call.args.last() else {
                return Err(invalid());
            };
            if call.args.trailing_punct()
                || closures
                    .insert(name.value(), (c.or2_token.span.byte_range().end, close))
                    .is_some()
            {
                return Err(invalid());
            }
        }
        if method == "revision" || method == "hash" {
            let open = call.paren_token.span.open().byte_range().end;
            let old = body[open..close].trim();
            if method == "revision" && old.parse::<i64>().ok() != Some(schema.schema_revision) {
                return Err(invalid());
            }
            if method == "hash" && old != "hash" && !generated_hash(old) {
                return Err(invalid());
            }
            let value = if method == "revision" {
                schema
                    .schema_revision
                    .checked_add(1)
                    .ok_or_else(invalid)?
                    .to_string()
            } else {
                format!("format!(\"{{hash}}-{hash}\")")
            };
            changes.push((open, close, value));
        }
        cursor = &call.receiver;
    }
    if seen.len() != 3 || !matches!(cursor, Expr::Call(_)) {
        return Err(invalid());
    }
    let mut types: BTreeSet<_> = schema.objects.iter().map(|o| o.name.as_str()).collect();
    let mut requested = BTreeSet::new();
    for obj in &batch.objects {
        if !requested.insert(&obj.name) || (!obj.extend && !types.insert(&obj.name)) {
            return Err(invalid());
        }
    }
    let mut id = schema.objects.iter().map(|o| o.id).max().unwrap_or(0);
    let mut additions = String::new();
    for obj in &batch.objects {
        let code = object_code(obj, schema, &types)?;
        if obj.extend {
            let &(a, b) = closures.get(&obj.name).ok_or_else(invalid)?;
            changes.push((a, b, format!(" ({}){code}", &body[a..b])));
        } else {
            id = id.checked_add(1).ok_or_else(invalid)?;
            write!(
                additions,
                ".object({:?}, {id}, |o| o{code})\n        ",
                obj.name
            )
            .unwrap();
        }
    }
    additions += &runtime_code(batch, schema, &types)?;
    let offset = insertion.ok_or_else(invalid)?;
    changes.push((offset, offset, additions));
    let mut updated = body.to_owned();
    changes.sort_by_key(|c| c.0);
    for (a, b, v) in changes.into_iter().rev() {
        updated.replace_range(a..b, &v);
    }
    Ok(format!(
        "{before}// frick:schema:start{updated}// frick:schema:end{after}"
    ))
}

pub(super) fn stage_files(root: &Path, temp: &Path, folder: &str) -> Result<(), CliError> {
    fs::create_dir_all(temp.join(folder)).map_err(io)?;
    for entry in fs::read_dir(root.join(folder)).map_err(io)? {
        let entry = entry.map_err(io)?;
        let path = Path::new(folder).join(entry.file_name());
        let ty = entry.file_type().map_err(io)?;
        if ty.is_dir() {
            stage_files(root, temp, path.to_str().ok_or_else(invalid)?)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), temp.join(path)).map_err(io)?;
        } else {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(super) fn cargo(temp: &Path, args: &[&str]) -> Result<(), CliError> {
    let mut cmd = Command::new("cargo");
    // Never reuse the original app binary for a staged schema (or vice versa).
    cmd.env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET_DIR");
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("FRICK_") {
            cmd.env_remove(k);
        }
    }
    if !cmd
        .args(args)
        .arg("--locked")
        .current_dir(temp)
        .output()
        .map_err(io)?
        .status
        .success()
    {
        return Err(CliError::failure(
            "change.build",
            "Staged generation or tests failed. Verify the trusted standalone starter builds with cargo run --locked.",
        ));
    }
    Ok(())
}

fn generated_hash(value: &str) -> bool {
    value
        .strip_prefix("format!(\"{hash}-")
        .and_then(|v| v.strip_suffix("\")"))
        .is_some_and(|s| s.len() == 24 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn marked(source: &str) -> Result<(&str, &str, &str), CliError> {
    let start = "// frick:schema:start";
    let end = "// frick:schema:end";
    if source.matches(start).count() != 1 || source.matches(end).count() != 1 {
        return Err(invalid());
    }
    let (before, rest) = source.split_once(start).ok_or_else(invalid)?;
    let (body, after) = rest.split_once(end).ok_or_else(invalid)?;
    Ok((before, body, after))
}

fn extras(batch: &Batch, revision: i64) -> BTreeMap<String, String> {
    let mut values = json!({});
    let mut tests = String::from(
        "#[test]\nfn access_contract() {\n    let schema: serde_json::Value=serde_json::from_str(include_str!(\"../schema.json\")).unwrap();\n",
    );
    for obj in &batch.objects {
        let name = &obj.name;
        if let Some(policy) = &obj.policy {
            writeln!(tests,"    let fields=schema[\"objects\"].as_array().unwrap().iter().find(|o|o[\"name\"]=={name:?}).unwrap()[\"fields\"].as_array().unwrap();").unwrap();
            writeln!(tests,"    assert_eq!(fields.iter().any(|f|f[\"name\"]==\"ownerUserId\" && f[\"required\"]==true && f[\"kind\"]==\"string\"),{});",policy=="owner").unwrap();
        }
        for f in &obj.fields {
            if let Some(default) = &f.default {
                values[name][&f.name] = default.clone();
            }
        }
    }
    tests.push_str("    assert!(schema[\"objects\"].is_array());\n}\n");
    let mut files = BTreeMap::from([(format!("tests/frick_access_r{revision}.rs"), tests)]);
    if values != json!({}) {
        files.insert(format!("src/frick_defaults_r{revision}.rs"),format!("pub fn defaults() -> serde_json::Value {{ serde_json::from_str({:?}).unwrap() }}\n",values.to_string()));
    }
    if !batch.jobs.is_empty() {
        files.insert(
            format!("src/frick_jobs_r{revision}.rs"),
            workers(&batch.jobs),
        );
    }
    files
}

pub(crate) fn run(parsed: &ParsedArgs, out: &mut Output) -> Result<i32, CliError> {
    let apply = parsed.positional(0) == Some("apply");
    if !apply && parsed.positional(0) != Some("plan") {
        return Err(CliError::usage("Use change plan --input change.json"));
    }
    let root = super::project::root().ok_or_else(invalid)?;
    super::app_checks::reject_live()?;
    let input = fs::read(
        parsed
            .flag_str("input")
            .ok_or_else(|| CliError::usage("Missing --input"))?,
    )
    .map_err(io)?;
    execute(parsed, out, &root, &input, BTreeMap::new(), &[])
}

pub(super) fn execute(
    parsed: &ParsedArgs,
    out: &mut Output,
    root: &Path,
    input: &[u8],
    additional: BTreeMap<String, String>,
    recipes: &[&str],
) -> Result<i32, CliError> {
    let apply = parsed.positional(0) == Some("apply");
    let batch: Batch = serde_json::from_slice(input).map_err(|_| invalid())?;
    let input = serde_json::from_slice::<Value>(input)
        .map_err(|_| invalid())?
        .to_string()
        .into_bytes();
    let base = super::readiness::fingerprint(root).ok_or_else(invalid)?;
    let id = format!("{:x}", Sha256::digest([base.as_bytes(), &input].concat()));
    let schema = super::schema::active_schema()?;
    let path = "src/main.rs";
    let source = fs::read_to_string(root.join(path)).map_err(io)?;
    let updated = transform(&source, &schema, &batch, &id[..24])?;
    super::verify::check_generated(root)?;
    let temp = tempfile::tempdir().map_err(io)?;
    let dir = temp.path();
    fs::create_dir(dir.join(".frick")).map_err(io)?;
    for name in ["Cargo.toml", "Cargo.lock", ".frick/starter.json"] {
        fs::copy(root.join(name), dir.join(name)).map_err(io)?;
    }
    stage_files(root, dir, "src")?;
    fs::create_dir(dir.join("tests")).map_err(io)?;
    let mut extra = extras(&batch, schema.schema_revision + 1);
    extra.extend(additional);
    for (name, text) in &extra {
        if root.join(name).symlink_metadata().is_ok() {
            return Err(CliError::refused("Change would replace a custom file"));
        }
        fs::write(dir.join(name), text).map_err(io)?;
    }
    fs::write(dir.join(path), &updated).map_err(io)?;
    cargo(dir, &["run", "--quiet"])?;
    let next: FrickSchema = serde_json::from_slice(&fs::read(dir.join("schema.json")).map_err(io)?)
        .map_err(|_| invalid())?;
    let lint = frick_schema::lint_schema_change(&next, &schema);
    if lint.breaking_count != 0
        || next.schema_revision != schema.schema_revision + 1
        || next.hash == schema.hash
    {
        return Err(invalid());
    }
    cargo(dir, &["test", "--quiet", "--tests"])?;
    let mut files = vec![path.to_owned()];
    files.extend(extra.into_keys());
    files.extend(super::schema::APP_OUTPUTS.map(str::to_owned));
    let mut digest = Sha256::new();
    digest.update(id.as_bytes());
    let mut delta = vec![];
    for name in &files {
        let new = fs::read(dir.join(name)).map_err(io)?;
        let hash = format!("{:x}", Sha256::digest(&new));
        digest.update(hash.as_bytes());
        let old = fs::read(root.join(name)).ok();
        if old.as_ref() != Some(&new) {
            delta.push(json!({"path":name,"before":old.map(|b|format!("{:x}",Sha256::digest(b))),"after":hash}));
        }
    }
    let plan = format!("{:x}", digest.finalize());
    if apply {
        if parsed.flag_str("confirm") != Some(&plan) {
            return Err(CliError::refused(
                "Stale change or missing --confirm <planId>. Preview again.",
            ));
        }
        super::change_files::commit(root, dir, &files, &base, None)?;
    }
    out.emit(&json!({"ok":true,"recipes":recipes,"command":format!("{} {}",if recipes.is_empty(){"change"}else{"recipe"},if apply{"apply"}else{"plan"}),"planId":plan,"files":files,"diff":delta,"schemaEdit":{"before":marked(&source)?.1,"after":marked(&updated)?.1},"revision":next.schema_revision,"breaking":lint.breaking_count,"objects":next.objects,"streams":next.streams,"events":next.events,"jobs":next.jobs,"applied":apply}));
    Ok(EXIT_OK)
}

#[test]
fn rejects_invalid_changes() {
    let schema = frick_protocol::foundation_schema();
    let types = BTreeSet::new();
    for spec in [
        json!({"name":"bad","kind":"bool","default":"yes"}),
        json!({"name":"ownerUserId","kind":"string"}),
        json!({"name":"link","kind":"ref","target":"Absent"}),
    ] {
        assert!(field_code(&serde_json::from_value(spec).unwrap(), 1, &types).is_err());
    }
    let batch: Batch = serde_json::from_value(json!({"objects":[]})).unwrap();
    assert!(transform("unmarked", &schema, &batch, "a").is_err());
}
