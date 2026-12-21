//! Stateless Streamable HTTP. Only framework routes are reachable
//! through this adapter, with the caller's session and resolved app.
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::{OriginalUri, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::post};
use frick_mcp::{
    DEFAULT_MCP_PROTOCOL_VERSION, FrickMcpServer, HttpCall, HttpMethod, HttpRequest, HttpResponse,
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::{ActiveApp, ResolvedApp, authenticate, inspect, new_request_id, objects, streams};
use crate::config::AllowedOrigin;
use crate::http::{AppState, public_router, respond_error};

pub(super) fn router(state: AppState) -> Router {
    if !state.config.mcp_enabled {
        return Router::new();
    }
    let runtime = public_router(state.clone())
        .merge(objects::router(state.clone()))
        .merge(streams::router(state.clone()))
        .merge(inspect::inspect_router(state.clone()));
    Router::new()
        .route("/mcp", post(dispatch))
        .with_state((state, runtime))
}

struct LocalRuntime {
    routes: Router,
    state: AppState,
    app: ResolvedApp,
    headers: HeaderMap,
}

#[async_trait::async_trait]
impl HttpCall for LocalRuntime {
    async fn call(&self, req: HttpRequest) -> Result<HttpResponse, String> {
        let object_change = matches!(
            req.url.split('/').collect::<Vec<_>>().as_slice(),
            ["", "objects", _, _, "mutate"]
        );
        let body = match req.method {
            HttpMethod::Get => Body::empty(),
            HttpMethod::Post
                if self.state.config.mcp_allow_writes
                    && (req.url == "/append" || object_change) =>
            {
                Body::from(
                    serde_json::to_vec(&req.body.ok_or("Missing write body")?)
                        .map_err(|e| e.to_string())?,
                )
            }
            HttpMethod::Post => return Err("MCP write denied".into()),
        };
        if req.url == "/schema" && self.state.apps.is_multi_app() {
            let app = self
                .state
                .apps
                .get(&self.app.resolved_id)
                .ok_or("Unknown app")?;
            return Ok(HttpResponse {
                status: 200,
                text: serde_json::to_string(&app.schema).map_err(|e| e.to_string())?,
            });
        }
        let mut request = Request::builder()
            .method(req.method.as_str())
            .uri(req.url)
            .extension(self.app.clone())
            .body(body)
            .map_err(|e| e.to_string())?;
        // Only forward session credentials. The outer JSON-RPC body and
        // its Content-Length are unrelated to this internal request.
        for key in ["authorization", "x-frick-session-token"] {
            if let Some(value) = self.headers.get(key) {
                request.headers_mut().insert(key, value.clone());
            }
        }
        if req.method == HttpMethod::Post {
            request.headers_mut().insert(
                header::CONTENT_TYPE,
                header::HeaderValue::from_static("application/json"),
            );
        }
        let response = self.routes.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 8 * 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        Ok(HttpResponse {
            status,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        })
    }
}

fn supported(version: &str) -> bool {
    matches!(
        version,
        "2025-03-26" | "2025-06-18" | DEFAULT_MCP_PROTOCOL_VERSION
    )
}

async fn dispatch(
    State((state, routes)): State<(AppState, Router)>,
    ActiveApp(app): ActiveApp,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    // The development CORS wildcard is insufficient for DNS rebinding protection.
    if let Some(origin) = headers.get(header::ORIGIN)
        && (headers.get_all(header::ORIGIN).iter().count() != 1
            || !state.config.allowed_origins.iter().any(|entry| {
                !matches!(entry, AllowedOrigin::Any)
                    && crate::cors::origin_allowed(std::slice::from_ref(entry), origin)
            }))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Err(error) = authenticate(&state, &headers).await {
        return respond_error(&error, &new_request_id());
    }
    if let Some(version) = headers.get("mcp-protocol-version")
        && !version.to_str().is_ok_and(supported)
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if !headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
        })
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let Ok(mut message) = serde_json::from_slice::<Value>(&body) else {
        return invalid(-32700, "Parse error");
    };
    if message["jsonrpc"] != "2.0"
        || !message["method"].is_string()
        || message
            .get("id")
            .is_some_and(|id| !id.is_string() && !id.is_number())
    {
        return invalid(-32600, "Invalid request");
    }
    // Never execute a tool from an unacknowledged notification.
    if message.get("id").is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    if message["method"] == "initialize"
        && let Some(version) = message.pointer_mut("/params/protocolVersion")
        && !version.as_str().is_some_and(supported)
    {
        *version = json!(DEFAULT_MCP_PROTOCOL_VERSION);
    }
    let allow_writes = state.config.mcp_allow_writes;
    let permissions = state.config.mcp_object_permissions.as_ref().map(|policy| {
        let schema = state
            .apps
            .get(&app.resolved_id)
            .map_or(&state.schema, |entry| &entry.schema);
        policy.for_types(schema.objects.iter().map(|obj| obj.name.as_str()))
    });
    let runtime = LocalRuntime {
        routes,
        state,
        app,
        headers,
    };
    let server = FrickMcpServer::mounted(
        uri.path().to_owned(),
        allow_writes,
        permissions,
        Arc::new(runtime),
    );
    match server.handle(&message).await {
        Some(reply) => Json(reply).into_response(),
        None => invalid(-32600, "Invalid request"),
    }
}

fn invalid(code: i32, message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"jsonrpc":"2.0","id":null,"error":{"code":code,"message":message}})),
    )
        .into_response()
}
