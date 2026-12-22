//! Recipes share change validation, source edits, generation and rollback.
use crate::{
    argv::ParsedArgs,
    errors::{CliError, EXIT_OK},
    output::Output,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};

struct Recipe {
    name: &'static str,
    object: &'static str,
    fields: &'static str,
    code: &'static str,
    test: &'static str,
}
macro_rules! recipe {
    ($name:literal,$object:literal,$fields:literal) => {
        Recipe {
            name: $name,
            object: $object,
            fields: $fields,
            code: include_str!(concat!("../recipes/", $name, ".mjs")),
            test: include_str!(concat!("../recipes/", $name, ".check.mjs")),
        }
    };
}
const REGISTRY: &[Recipe] = &[
    recipe!("sharing", "PrivateRecord", "title:string"),
    recipe!("workspaces", "Workspace", "title:string"),
    recipe!(
        "lists",
        "ListEdit",
        "entryId:string,title:string,rank:int,clock:int,removed:bool"
    ),
    recipe!(
        "chat",
        "Conversation",
        "messages:json,presence:json,readThrough:json"
    ),
    recipe!(
        "attachments",
        "Attachment",
        "blobId:string,filename:string,mimeType:string"
    ),
    recipe!("feeds", "Activity", "action:string,subject:string,at:int"),
    recipe!(
        "notifications",
        "DeliveryPreference",
        "enabled:bool,devices:json"
    ),
    recipe!("profiles", "Profile", "displayName:string,bio:string"),
    recipe!(
        "audit",
        "AuditEntry",
        "actor:string,action:string,subject:string,at:int"
    ),
];

pub(crate) fn run(args: &ParsedArgs, out: &mut Output) -> Result<i32, CliError> {
    let list = args.positional(0) == Some("list");
    if list {
        out.emit(&json!({"ok":true,"recipes":REGISTRY.iter().map(|r|json!({"name":r.name,"object":r.object,"dependencies":if r.name=="sharing"{vec![]}else{vec!["sharing"]}})).collect::<Vec<_>>()}));
        return Ok(EXIT_OK);
    }
    if !matches!(args.positional(0), Some("plan" | "apply")) {
        return Err(CliError::usage("Use recipe list, plan or apply"));
    }
    super::app_checks::reject_live()?;
    let root = super::project::root().ok_or_else(|| CliError::refused("Open a generated app"))?;
    let mut names = BTreeSet::from(["sharing"]);
    for n in args
        .flag_str("names")
        .ok_or_else(|| CliError::usage("Supply --names"))?
        .split(',')
    {
        if !REGISTRY.iter().any(|r| r.name == n) {
            return Err(CliError::usage("Unknown recipe. Run frick recipe list"));
        }
        names.insert(n);
    }
    let mut objects = vec![];
    let mut files = BTreeMap::new();
    let mut requested = vec![];
    let schema = super::schema::active_schema()?;
    for r in REGISTRY.iter().filter(|r| names.contains(r.name)) {
        requested.push(r.name);
        let source = format!("src/recipe-{}.mjs", r.name);
        let test = format!("tests/recipe-{}.check.mjs", r.name);
        let marker = format!("// Frick recipe {} v1\n", r.name);
        if root.join(&source).symlink_metadata().is_ok()
            || root.join(&test).symlink_metadata().is_ok()
        {
            if [&source, &test]
                .iter()
                .all(|p| fs::read_to_string(root.join(p)).is_ok_and(|s| s.starts_with(&marker)))
                && schema.objects.iter().any(|o| o.name == r.object)
            {
                continue;
            }
            return Err(CliError::refused(
                "Recipe collision or partial installation. Preserve custom files and resolve manually.",
            ));
        }
        if r.name == "attachments" {
            files.insert(
                "src/attachment_cleanup.rs".to_owned(),
                include_str!("../recipes/cleanup.rs.in").to_owned(),
            );
        }
        files.insert(source, format!("{marker}{}", r.code));
        files.insert(test, format!("{marker}{}", r.test));
        let fields: Vec<Value> = r
            .fields
            .split(',')
            .filter_map(|f| f.split_once(':'))
            .map(|(name, kind)| json!({"name":name,"kind":kind}))
            .collect();
        objects.push(json!({"name":r.object,"fields":fields,"policy":"owner"}));
    }
    if files.is_empty() {
        out.emit(
            &json!({"ok":true,"recipes":requested,"applied":false,"unchanged":true,"files":[]}),
        );
        return Ok(EXIT_OK);
    }
    super::changes::execute(
        args,
        out,
        &root,
        json!({"objects":objects}).to_string().as_bytes(),
        files,
        &requested,
    )
}
