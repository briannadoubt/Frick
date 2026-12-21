//! Exact-name object allowlist. An absent policy preserves the old tool set.
//! A configured empty map denies all object operations.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize, de};

pub const PERMISSIONS_ENV: &str = "FRICK_MCP_OBJECT_PERMISSIONS";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObjectPermission {
    Read,
    Create,
    Update,
    Delete,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct ObjectPermissions(BTreeMap<String, BTreeSet<ObjectPermission>>);

impl ObjectPermissions {
    /// Parse the same JSON used by both transports. Invalid input never
    /// falls back to unrestricted access.
    pub fn parse(raw: &str) -> Result<Self, String> {
        serde_json::from_str(raw).map_err(|err| format!("Invalid {PERMISSIONS_ENV}: {err}"))
    }

    pub fn from_env() -> Result<Option<Self>, String> {
        match std::env::var(PERMISSIONS_ENV) {
            Ok(value) => Self::parse(&value).map(Some),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(std::env::VarError::NotUnicode(_)) => {
                Err(format!("Invalid {PERMISSIONS_ENV} encoding"))
            }
        }
    }

    #[must_use]
    pub fn allows(&self, kind: &str, permission: ObjectPermission) -> bool {
        self.0
            .get(kind)
            .is_some_and(|grants| grants.contains(&permission))
    }

    pub(crate) fn types(&self, permission: ObjectPermission) -> impl Iterator<Item = &str> {
        self.0
            .iter()
            .filter(move |(_, grants)| grants.contains(&permission))
            .map(|(kind, _)| kind.as_str())
    }

    /// A multi-app server advertises only types declared by the selected app.
    #[must_use]
    pub fn for_types<'a>(&self, names: impl Iterator<Item = &'a str>) -> Self {
        Self(
            names
                .filter_map(|name| {
                    self.0
                        .get_key_value(name)
                        .map(|(key, grants)| (key.clone(), grants.clone()))
                })
                .collect(),
        )
    }
}

// A plain map deserializer silently takes the last of two conflicting rules.
impl<'de> Deserialize<'de> for ObjectPermissions {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Rules;
        impl<'de> de::Visitor<'de> for Rules {
            type Value = ObjectPermissions;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(
                    "an object mapping type names to arrays of read, create, update or delete",
                )
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut rules = BTreeMap::new();
                while let Some((name, grants)) =
                    map.next_entry::<String, BTreeSet<ObjectPermission>>()?
                {
                    if name.is_empty()
                        || name.trim() != name
                        || matches!(name.as_str(), "*" | "." | "..")
                    {
                        return Err(de::Error::custom("expected an exact object type name"));
                    }
                    if rules.insert(name, grants).is_some() {
                        return Err(de::Error::custom("duplicate object type"));
                    }
                }
                Ok(ObjectPermissions(rules))
            }
        }
        deserializer.deserialize_map(Rules)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_rules_instead_of_granting_access() {
        for raw in [
            "",
            "null",
            "[]",
            r#"{"Note":"read"}"#,
            r#"{"Note":["write"]}"#,
            r#"{"Note":[],"Note":["read"]}"#,
            r#"{"*":["read"]}"#,
            r#"{" Note":["create"]}"#,
        ] {
            assert!(ObjectPermissions::parse(raw).is_err(), "{raw}");
        }
    }
}
