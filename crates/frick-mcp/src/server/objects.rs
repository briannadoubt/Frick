//! The object tool contract is shared by stdio and mounted MCP.
use super::{FrickMcpServer, HttpMethod, object_schema, text_result, tool, url_encode_component};
use crate::{ObjectPermission, ObjectPermissions};
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    List,
    Read,
    Create,
    Update,
    Delete,
}

impl Operation {
    pub(super) const READS: [Self; 2] = [Self::List, Self::Read];
    pub(super) const WRITES: [Self; 3] = [Self::Create, Self::Update, Self::Delete];

    fn definition(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::List => (
                "frick_list_objects",
                "List Frick Objects",
                "List visible records of one schema type. Read a record by ID to obtain its version.",
            ),
            Self::Read => (
                "frick_read_object",
                "Read Frick Object",
                "Read one visible record and its version.",
            ),
            Self::Create => (
                "frick_create_object",
                "Create Frick Object",
                "Create a new record with a caller-chosen ID. Fails if the ID already exists.",
            ),
            Self::Update => (
                "frick_update_object",
                "Update Frick Object",
                "Replace supplied top-level fields and preserve omitted fields. Use the version returned by frick_read_object.",
            ),
            Self::Delete => (
                "frick_delete_object",
                "Delete Frick Object",
                "Delete one record permanently. Use the version returned by frick_read_object.",
            ),
        }
    }

    pub(super) fn named(name: &str) -> Option<Self> {
        Self::READS
            .into_iter()
            .chain(Self::WRITES)
            .find(|op| op.definition().0 == name)
    }

    fn permission(self) -> ObjectPermission {
        match self {
            Self::List | Self::Read => ObjectPermission::Read,
            Self::Create => ObjectPermission::Create,
            Self::Update => ObjectPermission::Update,
            Self::Delete => ObjectPermission::Delete,
        }
    }

    pub(super) fn tool(self, policy: Option<&ObjectPermissions>) -> Option<Value> {
        let (name, title, description) = self.definition();
        let mut props =
            json!({"type":{"type":"string","minLength":1,"description":"Schema object type"}});
        if let Some(policy) = policy {
            let names: Vec<_> = policy.types(self.permission()).collect();
            if names.is_empty() {
                return None;
            }
            props["type"]["enum"] = json!(names);
        }
        let mut required = vec!["type"];
        if self != Self::List {
            props["id"] = json!({"type":"string","minLength":1});
            required.push("id");
        }
        if matches!(self, Self::Create | Self::Update) {
            props["fields"] = json!({"type":"object","description":"Schema fields, excluding id"});
            required.push("fields");
        }
        if matches!(self, Self::Update | Self::Delete) {
            props["expectedVersion"] = json!({"type":"integer","minimum":1});
            required.push("expectedVersion");
        }
        let mut result = tool(name, title, description, object_schema(props, &required));
        let write = Self::WRITES.contains(&self);
        result["annotations"] = json!({"readOnlyHint":!write,"destructiveHint":matches!(self,Self::Update|Self::Delete)});
        Some(result)
    }

    pub(super) async fn call(self, server: &FrickMcpServer, args: &Value) -> Value {
        if Self::WRITES.contains(&self) && !server.allow_writes {
            return text_result(json!({"error":"MCP is read-only"}), true);
        }
        if let Some(policy) = &server.object_permissions
            && !args["type"]
                .as_str()
                .is_some_and(|kind| policy.allows(kind, self.permission()))
        {
            return text_result(
                json!({"ok":false,"status":403,"code":"auth.forbidden","error":"MCP operation not allowed for this object type"}),
                true,
            );
        }
        let result = match self.request(args) {
            Ok((path, None)) => server.fetch_runtime(&path).await,
            Ok((path, Some(body))) => {
                server
                    .request_runtime(HttpMethod::Post, &path, Some(body))
                    .await
            }
            Err(message) => return text_result(json!({"error":message}), true),
        };
        let failed = result["ok"] == false;
        text_result(result, failed)
    }

    fn request(self, args: &Value) -> Result<(String, Option<Value>), &'static str> {
        let segment = |key: &str| {
            args[key]
                .as_str()
                .filter(|s| !s.trim().is_empty() && !matches!(*s, "." | ".."))
                .map(url_encode_component)
                .ok_or("Invalid object type or id")
        };
        let kind = segment("type")?;
        if self == Self::List {
            return Ok((format!("/objects?type={kind}"), None));
        }
        let id = segment("id")?;
        let path = format!("/objects/{kind}/{id}");
        let operation = match self {
            Self::List | Self::Read => return Ok((path, None)),
            Self::Create => "create",
            Self::Update => "update",
            Self::Delete => "delete",
        };
        let mut body = json!({"operation":operation});
        if self != Self::Delete {
            let fields = args["fields"]
                .as_object()
                .ok_or("fields must be an object")?;
            if fields.contains_key("id") {
                return Err("Supply id separately from fields");
            }
            body["fields"] = args["fields"].clone();
        }
        if self != Self::Create {
            let version = args["expectedVersion"]
                .as_i64()
                .filter(|v| *v > 0 && *v < i64::MAX)
                .ok_or("Read the object first and supply a positive expectedVersion")?;
            body["expectedVersion"] = json!(version);
        }
        Ok((format!("{path}/mutate"), Some(body)))
    }
}
