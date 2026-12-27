//! Versioned single-record reads and conditional changes for both MCP
//! transports. The existing upsert route intentionally permits LWW writes.
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use frick_protocol::Value;
use frick_store::{ObjectMutation, StoreError, VersionedObject};
use serde::Deserialize;
use serde_json::json;

use super::{
    ActiveApp, AppState, Principal, ServerError, authenticate, conflict_response, new_request_id,
    owner_field_for_type, per_record_read_authz_active, respond_error, store_error,
    subscriber_can_read_object_with_hooks, value_to_json, write_decision,
};
use crate::object_visibility::is_object_visible_to_user;
use crate::routes::{map_get, without_envelope_id};

async fn visible_row(
    state: &AppState,
    active: &ActiveApp,
    principal: &Principal,
    kind: &str,
    id: &str,
) -> Result<VersionedObject, ServerError> {
    let row = state
        .store
        .read_object_versioned(&principal.tenant_id, active.app_id(), kind, id)
        .await
        .map_err(|_| ServerError::Internal)?
        .ok_or(ServerError::ObjectNotFound)?;
    if !subscriber_can_read_object_with_hooks(
        &state.store,
        &state.policy_hooks,
        state.config.object_visibility_mode,
        owner_field_for_type(&state.schema, kind),
        principal,
        kind,
        &row.value,
        per_record_read_authz_active(&state.store).await,
        None,
    )
    .await
    {
        return Err(ServerError::ObjectNotFound);
    }
    Ok(row)
}

pub(super) async fn read(
    State(state): State<AppState>,
    active: ActiveApp,
    Path((kind, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let request_id = new_request_id();
    let (principal, _) = match authenticate(&state, &headers).await {
        Ok(p) => p,
        Err(e) => return respond_error(&e, &request_id),
    };
    match visible_row(&state, &active, &principal, &kind, &id).await {
        Ok(row) => (
            [(header::ETAG, row.version.to_string())],
            axum::Json(json!({
                "schemaHash": state.schema.hash,
                "object": value_to_json(&row.value),
                "version": row.version,
            })),
        )
            .into_response(),
        Err(e) => respond_error(&e, &request_id),
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Change {
    Create {
        fields: Value,
    },
    Update {
        fields: Value,
        expected_version: i64,
    },
    Delete {
        expected_version: i64,
    },
}

impl Change {
    fn expected_version(&self) -> Result<Option<i64>, ServerError> {
        match self {
            Self::Create { .. } => Ok(None),
            Self::Update {
                expected_version, ..
            }
            | Self::Delete { expected_version } => {
                if *expected_version <= 0 || *expected_version == i64::MAX {
                    return Err(invalid("Invalid expectedVersion"));
                }
                Ok(Some(*expected_version))
            }
        }
    }
}

fn invalid(message: &str) -> ServerError {
    ServerError::BadRequest {
        message: message.into(),
    }
}

// Merge only top-level fields. Keep native values (including binary fields)
// intact and pass the complete new record to the normal write hooks.
fn merge(current: Option<&Value>, fields: Value) -> Result<Value, ServerError> {
    let Value::Map(mut changes) = fields else {
        return Err(invalid("fields must be an object"));
    };
    if changes.iter().any(|(key, _)| key.as_str() == Some("id")) {
        return Err(invalid("id belongs in the path, not fields"));
    }
    if let Some(current) = current {
        if changes.is_empty() {
            return Err(invalid("Update requires at least one field"));
        }
        let Value::Map(existing) = without_envelope_id(current) else {
            return Err(ServerError::Internal);
        };
        changes.extend(
            existing
                .into_iter()
                .filter(|(key, _)| !changes.iter().any(|(k, _)| k == key))
                .collect::<Vec<_>>(),
        );
    }
    Ok(Value::Map(changes))
}

// Missing owners are visible tenant-wide for legacy records. Give new
// owner-scoped rows an explicit owner before running write policy hooks.
fn create_value(
    state: &AppState,
    principal: &Principal,
    owner: Option<&str>,
    fields: Value,
) -> Result<Value, ServerError> {
    let mut value = merge(None, fields)?;
    if let Some(field) = owner
        && state.config.object_visibility_mode
            == crate::object_visibility::ObjectVisibilityMode::OwnerScoped
    {
        match map_get(&value, field) {
            Some(user) if user.as_str() != Some(principal.user_id.as_str()) => {
                return Err(invalid("New records must belong to the caller"));
            }
            None => {
                if let Value::Map(entries) = &mut value {
                    entries.push((Value::from(field), Value::from(principal.user_id.as_str())));
                }
            }
            _ => {}
        }
    }
    Ok(value)
}

async fn prepare(
    state: &AppState,
    active: &ActiveApp,
    principal: &Principal,
    kind: &str,
    id: &str,
    change: Change,
) -> Result<(ObjectMutation, Option<frick_store::ObjectGuard>), ServerError> {
    let schema = state
        .apps
        .get(active.resolved_id())
        .map_or(&state.schema, |app| &app.schema);
    let definition = frick_protocol::schema::object_by_name(schema, kind)
        .map_err(|_| invalid("Unknown object type"))?;
    let owner_field = owner_field_for_type(&state.schema, kind);
    let expected_version = change.expected_version()?;
    let current = if let Some(expected) = expected_version {
        let row = visible_row(state, active, principal, kind, id).await?;
        // Check before merging, then check again in the atomic commit.
        if expected != row.version {
            return Err(ServerError::StorageConflict {
                detail: Value::Map(vec![
                    (Value::from("expectedVersion"), Value::from(expected)),
                    (Value::from("actualVersion"), Value::from(row.version)),
                ]),
            });
        }
        Some(row.value)
    } else {
        None
    };
    // A read grant alone must not confer write access to an owned row.
    if let Some(row) = &current
        && !principal.is_admin()
        && !is_object_visible_to_user(
            state.config.object_visibility_mode,
            owner_field,
            row,
            &principal.user_id,
        )
        && !state
            .store
            .grants()
            .has_active_grant_for(&principal.tenant_id, &principal.user_id, kind, id, "write")
            .await
            .map_err(|_| ServerError::Internal)?
    {
        return Err(ServerError::Authorization {
            message: "Write grant required".into(),
            reason: Some("ownerMismatch".into()),
        });
    }
    let mut value = match change {
        Change::Create { fields } => Some(create_value(state, principal, owner_field, fields)?),
        Change::Update { fields, .. } => Some(merge(current.as_ref(), fields)?),
        Change::Delete { .. } => None,
    };
    if let (Some(field), Some(before), Some(after)) =
        (owner_field, current.as_ref(), value.as_ref())
        && map_get(before, field) != map_get(after, field)
    {
        return Err(invalid("Cannot change the record owner"));
    }
    if let Some(record) = &value {
        for field in &definition.fields {
            if field.required
                && field.name != "id"
                && map_get(record, &field.name).is_none_or(Value::is_nil)
            {
                return Err(invalid(&format!("Missing required field {}", field.name)));
            }
        }
    }
    let guard = write_decision(state, principal, active.app_id(), kind, id, value.as_mut())
        .await?
        .map(|(g, _)| g);
    let tenant_id = principal.tenant_id.clone();
    let object_type = kind.to_owned();
    let object_id = id.to_owned();
    Ok((
        match value {
            Some(value) => ObjectMutation::Upsert {
                tenant_id,
                object_type,
                object_id,
                expected_version,
                value,
            },
            None => ObjectMutation::Delete {
                tenant_id,
                object_type,
                object_id,
                expected_version,
            },
        },
        guard,
    ))
}

fn local_trace(headers: &HeaderMap, env: crate::config::FrickEnv) -> Option<&str> {
    headers
        .get("x-frick-trace-id")
        .filter(|_| !env.is_production())
        .and_then(|value| value.to_str().ok())
        .filter(|value| uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == *value))
}

async fn record_failure(
    state: &AppState,
    active: &ActiveApp,
    principal: &Principal,
    headers: &HeaderMap,
    request_id: &str,
    status: StatusCode,
) {
    let client = headers
        .get("x-frick-client-revision")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u32>().ok());
    let schema = state
        .apps
        .get(active.resolved_id())
        .map_or(&state.schema, |app| &app.schema);
    let trace = local_trace(headers, state.config.env).unwrap_or(request_id);
    let fields = json!({"traceId":trace,"mutationId":request_id,"status":status.as_u16(),
                "clientRevision":client,"minimumClientRevision":schema.minimum_client_revision});
    state
        .store
        .devtools_events()
        .record(
            &frick_store::DevToolsEventInput {
                kind: "mutation.failed".into(),
                tenant_id: Some(principal.tenant_id.clone()),
                occurred_at: None,
                fields_json: Some(fields.to_string()),
            },
            crate::routes::now_ms(),
        )
        .await;
}

pub(super) async fn mutate(
    State(state): State<AppState>,
    active: ActiveApp,
    Path((kind, id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request_id = new_request_id();
    let (principal, _) = match authenticate(&state, &headers).await {
        Ok(p) => p,
        Err(e) => return respond_error(&e, &request_id),
    };
    let change = match serde_json::from_slice::<Change>(&body) {
        Ok(change) => change,
        Err(e) => return respond_error(&invalid(&e.to_string()), &request_id),
    };
    let (mutation, guard) = match prepare(&state, &active, &principal, &kind, &id, change).await {
        Ok(m) => m,
        Err(e) => {
            let response = respond_error(&e, &request_id);
            record_failure(
                &state,
                &active,
                &principal,
                &headers,
                &request_id,
                response.status(),
            )
            .await;
            return response;
        }
    };
    let result = if let Some(guard) = guard {
        state
            .store
            .apply_guarded_object(active.app_id(), mutation, &principal.user_id, guard)
            .await
            .map(|r| vec![r])
    } else {
        state
            .store
            .apply_object_batch(active.app_id(), vec![mutation], Some(&principal.user_id))
            .await
    };
    // A competing writer can invalidate a version between prepare and commit.
    if matches!(result, Err(StoreError::ObjectVersionConflict { .. })) {
        record_failure(
            &state,
            &active,
            &principal,
            &headers,
            &request_id,
            StatusCode::CONFLICT,
        )
        .await;
    }
    match result {
        Ok(results) => {
            let Some(result) = results.first() else {
                return respond_error(&ServerError::Internal, &request_id);
            };
            let status = if result.previous_version.is_none() {
                StatusCode::CREATED
            } else {
                StatusCode::OK
            };
            (
                status,
                axum::Json(json!({
                    "ok": true,
                    "type": kind,
                    "id": id,
                    "version": result.version,
                    "previousVersion": result.previous_version,
                    "deleted": result.version.is_none(),
                })),
            )
                .into_response()
        }
        // A duplicate create must not disclose the hidden row's version.
        Err(StoreError::ObjectVersionConflict {
            expected_version: None,
            ..
        }) => respond_error(
            &ServerError::StorageConflict { detail: Value::Nil },
            &request_id,
        ),
        Err(StoreError::ObjectVersionConflict {
            expected_version,
            actual_version,
            ..
        }) => conflict_response(
            &state,
            &principal.tenant_id,
            &kind,
            &id,
            expected_version,
            actual_version,
            state.store.object_merge_policy(&kind),
        ),
        Err(StoreError::CrossAppAccess { .. }) => {
            respond_error(&ServerError::ObjectNotFound, &request_id)
        }
        Err(e) => respond_error(&store_error(&e), &request_id),
    }
}

#[test]
fn trace_header_is_local_and_canonical() {
    use crate::config::FrickEnv;
    let mut headers = HeaderMap::new();
    for value in [
        "sensitive",
        "77613D20-12B7-4994-9821-822B80553760",
        "77613d2012b749949821822b80553760",
    ] {
        headers.insert("x-frick-trace-id", value.parse().unwrap());
        assert_eq!(local_trace(&headers, FrickEnv::Development), None);
    }
    let id = "77613d20-12b7-4994-9821-822b80553760";
    headers.insert("x-frick-trace-id", id.parse().unwrap());
    assert_eq!(local_trace(&headers, FrickEnv::Development), Some(id));
    assert_eq!(local_trace(&headers, FrickEnv::Production), None);
}
