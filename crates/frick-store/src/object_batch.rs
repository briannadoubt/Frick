//! Atomic, version-checked native object changes for trusted server commands.
use crate::{FrickStore, FrickStoreWriteEvent, StoreError};
use frick_protocol::Value;

/// A native object and its version read from the same row.
#[derive(Debug, Clone)]
pub struct VersionedObject {
    pub value: Value,
    pub version: i64,
}
/// Exact preconditions are mandatory: `None` means absent, `Some(n)` means version n.
/// All entries share the batch app but may span tenants. Callers authorize every tenant.
#[derive(Debug, Clone)]
pub enum ObjectMutation {
    Check {
        tenant_id: String,
        object_type: String,
        object_id: String,
        expected_version: Option<i64>,
    },
    Upsert {
        tenant_id: String,
        object_type: String,
        object_id: String,
        expected_version: Option<i64>,
        value: Value,
    },
    Delete {
        tenant_id: String,
        object_type: String,
        object_id: String,
        expected_version: Option<i64>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectBatchResult {
    pub tenant_id: String,
    pub object_type: String,
    pub object_id: String,
    pub previous_version: Option<i64>,
    pub version: Option<i64>,
    pub changed: bool,
}
/// Pins an authorization decision to the exact stored bytes (including across
/// delete/recreate) and optionally to a still-active writer grant.
#[derive(Clone, Default)]
pub struct ObjectGuard {
    pub(crate) packed: Option<Vec<u8>>,
    pub(crate) grant: Option<(String, String)>,
}
impl ObjectGuard {
    pub fn require_grant(&mut self, owner: &str, writer: &str) {
        self.grant = Some((owner.into(), writer.into()));
    }
}

pub(crate) struct PreparedMutation {
    pub guard: Option<ObjectGuard>,
    pub tenant: String,
    pub kind: String,
    pub id: String,
    pub expected: Option<i64>,
    pub action: PreparedAction,
}
pub(crate) enum PreparedAction {
    Check,
    Upsert(Vec<u8>),
    Delete,
}
impl PreparedMutation {
    pub(crate) fn validate_current(
        &self,
        app: &str,
        current: Option<(&str, i64)>,
    ) -> Result<(), StoreError> {
        if let Some((owner, _)) = current
            && owner != app
        {
            return Err(StoreError::CrossAppAccess {
                requested_app_id: app.into(),
                owner_app_id: owner.into(),
                tenant_id: self.tenant.clone(),
                object_type: self.kind.clone(),
                object_id: self.id.clone(),
            });
        }
        if current.map(|(_, v)| v) != self.expected {
            return Err(StoreError::ObjectVersionConflict {
                tenant_id: self.tenant.clone(),
                object_type: self.kind.clone(),
                object_id: self.id.clone(),
                expected_version: self.expected,
                actual_version: current.map_or(0, |(_, v)| v),
            });
        }
        Ok(())
    }
    pub(crate) fn outcome(&self) -> ObjectBatchResult {
        let (version, changed) = match self.action {
            PreparedAction::Check => (self.expected, false),
            PreparedAction::Delete => (None, self.expected.is_some()),
            PreparedAction::Upsert(_) => (Some(self.expected.unwrap_or(0) + 1), true),
        };
        ObjectBatchResult {
            tenant_id: self.tenant.clone(),
            object_type: self.kind.clone(),
            object_id: self.id.clone(),
            previous_version: self.expected,
            version,
            changed,
        }
    }
}
impl FrickStore {
    /// Read one native packed/encrypted object and its version atomically.
    pub async fn read_object_versioned(
        &self,
        tenant_id: &str,
        app_id: &str,
        object_type: &str,
        object_id: &str,
    ) -> Result<Option<VersionedObject>, StoreError> {
        self.objects()
            .read_versioned(tenant_id, object_type, object_id, app_id)
            .await
    }
    /// Capture the same encrypted or plaintext bytes used for authorization.
    pub async fn read_for_write(
        &self,
        tenant: &str,
        app: &str,
        kind: &str,
        id: &str,
    ) -> Result<(Option<VersionedObject>, ObjectGuard), StoreError> {
        let row=self.sql_driver().get("SELECT packed,version FROM objects WHERE app_id=? AND tenant_id=? AND object_type=? AND object_id=?", &[app.into(),tenant.into(),kind.into(),id.into()]).await?;
        let Some(row) = row else {
            return Ok((None, ObjectGuard::default()));
        };
        let packed = row
            .blob("packed")
            .ok_or_else(|| StoreError::driver("objects.packed missing"))?;
        let value = self.objects().unpack_bytes(tenant, packed)?;
        let version = row
            .i64("version")
            .ok_or_else(|| StoreError::driver("objects.version missing"))?;
        Ok((
            Some(VersionedObject { value, version }),
            ObjectGuard {
                packed: Some(packed.to_vec()),
                grant: None,
            },
        ))
    }

    /// Commit a single pre-authorized mutation with atomic snapshot and grant checks.
    pub async fn apply_guarded_object(
        &self,
        app: &str,
        mutation: ObjectMutation,
        writer: &str,
        guard: ObjectGuard,
    ) -> Result<ObjectBatchResult, StoreError> {
        self.commit_objects(app, vec![mutation], Some(writer), Some(guard))
            .await?
            .pop()
            .ok_or_else(|| StoreError::store("missing mutation result"))
    }

    /// Atomic trusted-server batch, limited to 4096 records and 8 MiB packed data.
    /// This bypasses route authorization; the host MUST authorize all inputs.
    /// Duplicate keys are rejected. Preconditions apply even to LWW schemas.
    /// Listeners fire only after commit; notifications are not a durable outbox.
    #[allow(clippy::too_many_lines)] // Keep preparation, commit and notification ordering together.
    pub async fn apply_object_batch(
        &self,
        app_id: &str,
        mutations: Vec<ObjectMutation>,
        writer_user_id: Option<&str>,
    ) -> Result<Vec<ObjectBatchResult>, StoreError> {
        self.commit_objects(app_id, mutations, writer_user_id, None)
            .await
    }

    #[allow(clippy::too_many_lines)]
    async fn commit_objects(
        &self,
        app_id: &str,
        mutations: Vec<ObjectMutation>,
        writer_user_id: Option<&str>,
        mut guard: Option<ObjectGuard>,
    ) -> Result<Vec<ObjectBatchResult>, StoreError> {
        if app_id.is_empty() || mutations.len() > 4096 {
            return Err(StoreError::store("invalid or oversized object batch"));
        }
        let objects = self.objects();
        let mut prepared = Vec::with_capacity(mutations.len());
        let mut events = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut bytes = 0usize;
        for mutation in mutations {
            let (tenant, kind, id, expected, action, value) = match mutation {
                ObjectMutation::Check {
                    tenant_id,
                    object_type,
                    object_id,
                    expected_version,
                } => (tenant_id, object_type, object_id, expected_version, 0, None),
                ObjectMutation::Upsert {
                    tenant_id,
                    object_type,
                    object_id,
                    expected_version,
                    value,
                } => (
                    tenant_id,
                    object_type,
                    object_id,
                    expected_version,
                    1,
                    Some(value),
                ),
                ObjectMutation::Delete {
                    tenant_id,
                    object_type,
                    object_id,
                    expected_version,
                } => (tenant_id, object_type, object_id, expected_version, 2, None),
            };
            if tenant.is_empty()
                || id.is_empty()
                || expected.is_some_and(|n| n <= 0 || n == i64::MAX)
                || !seen.insert((tenant.clone(), kind.clone(), id.clone()))
            {
                return Err(StoreError::store(
                    "invalid or duplicate object batch key/version",
                ));
            }
            if !self.schema.objects.iter().any(|o| o.name == kind) {
                return Err(StoreError::store("unknown object batch type"));
            }
            let action = match action {
                1 => {
                    let value = value.ok_or_else(|| StoreError::store("missing upsert value"))?;
                    let packed = objects.pack(&tenant, &kind, &id, &value)?;
                    bytes = bytes.saturating_add(packed.len());
                    if bytes > 8 * 1024 * 1024 {
                        return Err(StoreError::store("object batch exceeds 8 MiB"));
                    }
                    // Decode exactly the bytes being committed, not a later reread.
                    let event_value = objects.unpack_bytes(&tenant, &packed)?;
                    events.push(FrickStoreWriteEvent::ObjectUpsert {
                        tenant_id: tenant.clone(),
                        app_id: app_id.into(),
                        object_type: kind.clone(),
                        object_id: id.clone(),
                        object: event_value,
                        writer_user_id: writer_user_id.map(str::to_string),
                    });
                    PreparedAction::Upsert(packed)
                }
                2 => {
                    if expected.is_some() {
                        events.push(FrickStoreWriteEvent::ObjectDelete {
                            tenant_id: tenant.clone(),
                            app_id: app_id.into(),
                            object_type: kind.clone(),
                            object_id: id.clone(),
                        });
                    }
                    PreparedAction::Delete
                }
                _ => PreparedAction::Check,
            };
            prepared.push(PreparedMutation {
                guard: guard.take(),
                tenant,
                kind,
                id,
                expected,
                action,
            });
        }
        let result = self
            .sql_driver()
            .atomic_objects(app_id, &prepared, self.clock.now_ms())
            .await?;
        // No await between commit and the synchronous notifications.
        for event in &events {
            self.notify_batch_event(event);
        }
        for event in &events {
            if let FrickStoreWriteEvent::ObjectUpsert { tenant_id, .. }
            | FrickStoreWriteEvent::ObjectDelete { tenant_id, .. } = event
            {
                self.run_search_projector(tenant_id, event).await;
            }
        }
        Ok(result)
    }
}

pub(crate) fn execute_sqlite(
    connection: &mut rusqlite::Connection,
    app: &str,
    mutations: &[PreparedMutation],
    now: i64,
) -> Result<Vec<ObjectBatchResult>, StoreError> {
    use rusqlite::{OptionalExtension, params};
    let tx = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(StoreError::sqlite)?;
    for m in mutations {
        let current:Option<(String,i64)>=tx.query_row("SELECT app_id,version FROM objects WHERE tenant_id=?1 AND object_type=?2 AND object_id=?3",params![m.tenant,m.kind,m.id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(StoreError::sqlite)?;
        m.validate_current(app, current.as_ref().map(|(a, v)| (a.as_str(), *v)))?;
        if let Some(g) = &m.guard {
            let packed:Option<Vec<u8>>=tx.query_row("SELECT packed FROM objects WHERE tenant_id=? AND object_type=? AND object_id=?",params![m.tenant,m.kind,m.id],|r|r.get(0)).optional().map_err(StoreError::sqlite)?;
            if packed != g.packed {
                return Err(StoreError::ObjectAccessChanged);
            }
            if let Some((owner, user)) = &g.grant {
                let active:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM grants WHERE tenant_id=? AND record_type=? AND record_id=? AND owner_user_id=? AND grantee_user_id=? AND permission='write' AND revoked_at IS NULL)", params![m.tenant,m.kind,m.id,owner,user],|r|r.get(0)).map_err(StoreError::sqlite)?;
                if !active {
                    return Err(StoreError::ObjectAccessChanged);
                }
            }
        }
    }
    let now = crate::stores::blob_bytes::iso_from_epoch_ms(now);
    for m in mutations {
        match &m.action {
            PreparedAction::Check => {}
            PreparedAction::Delete => {
                tx.execute("DELETE FROM objects WHERE app_id=?1 AND tenant_id=?2 AND object_type=?3 AND object_id=?4",params![app,m.tenant,m.kind,m.id]).map_err(StoreError::sqlite)?;
            }
            PreparedAction::Upsert(packed) => {
                tx.execute("INSERT INTO objects(app_id,tenant_id,object_type,object_id,version,packed,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(tenant_id,object_type,object_id) DO UPDATE SET version=excluded.version,packed=excluded.packed,updated_at=excluded.updated_at",params![app,m.tenant,m.kind,m.id,m.expected.unwrap_or(0)+1,packed,now]).map_err(StoreError::sqlite)?;
            }
        }
    }
    tx.commit().map_err(StoreError::sqlite)?;
    Ok(mutations.iter().map(PreparedMutation::outcome).collect())
}
