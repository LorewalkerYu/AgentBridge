use axum::{
    extract::Request,
    extract::{Path, State},
    http::{header, StatusCode as Http},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use bridge_core::{Error, Mailbox};
use serde::Deserialize;
use serde_json::json;
use std::sync::{Arc, Mutex};

pub(super) type Inbox = Arc<Shared>;
#[derive(Default)]
pub(super) struct Shared {
    pub mailbox: Mutex<Mailbox>,
    pub wake: tokio::sync::Notify,
}

pub(super) fn router(inbox: Inbox, workers: Arc<super::Workers>) -> Router {
    Router::new()
        .route("/mcp", post(super::mcp::handle))
        .layer(axum::Extension(workers))
        .route("/messages", post(submit))
        .route("/messages/{id}", get(query))
        .route("/messages/{id}/cancel", post(cancel))
        .route("/messages/{id}/approvals/{aid}", post(decide))
        .route("/messages/{id}/ack", post(ack))
        .route_layer(middleware::from_fn(|req: Request, next: Next| async move {
            // This API is for local clients, not requests initiated by websites.
            if req.headers().contains_key(header::ORIGIN) {
                return Http::FORBIDDEN.into_response();
            }
            let mut response = next.run(req).await;
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                header::HeaderValue::from_static("no-store"),
            );
            response
        }))
        .route("/health", get(|| async { "AgentBridge OK" }))
        .with_state(inbox)
}
fn status(e: Error) -> Http {
    match e {
        Error::ModelUnavailable => Http::FORBIDDEN,
        Error::Invalid => Http::BAD_REQUEST,
        Error::NotFound => Http::NOT_FOUND,
        Error::Conflict => Http::CONFLICT,
        Error::Full => Http::TOO_MANY_REQUESTS,
    }
}

#[derive(Deserialize)]
struct Submit {
    #[serde(default)]
    session: String,
    message: String,
    cwd: Option<String>,
    model: Option<String>,
}
async fn submit(
    State(inbox): State<Inbox>,
    Json(input): Json<Submit>,
) -> Result<impl IntoResponse, Http> {
    let cwd = input
        .cwd
        .as_deref()
        .map(bridge_acp::normalize_directory)
        .transpose()
        .map_err(|_| Http::BAD_REQUEST)?;
    let mut mailbox = inbox.mailbox.lock().unwrap();
    if cwd.is_some() {
        mailbox
            .check_target(&input.session, cwd.as_deref())
            .map_err(|_| Http::CONFLICT)?;
    }
    let id = mailbox
        .submit_model(&input.session, &input.message, input.model.as_deref())
        .map_err(status)?;
    inbox.wake.notify_waiters();
    Ok((Http::ACCEPTED, Json(json!({"id":id}))))
}
async fn query(State(inbox): State<Inbox>, Path(id): Path<String>) -> Result<Response, Http> {
    let inbox = inbox.mailbox.lock().unwrap();
    let m = inbox.get(&id).map_err(status)?;
    Ok(Json(message_view(m, inbox.blocking_approval(m))).into_response())
}
pub(super) fn message_view(
    m: &bridge_core::Message,
    blocked_by: Option<&str>,
) -> serde_json::Value {
    // Desktop history also holds the request and its origin; keep those out of HTTP responses.
    let mut result = json!({"id":m.id,"status":m.status,"reply":m.reply,"ack":m.ack});
    if let Some(id) = blocked_by {
        result["blockedByApproval"] = json!(id)
    }
    if let Some(model) = &m.model {
        result["model"] = json!(model)
    }
    if matches!(
        m.status,
        bridge_core::StatusCode::Running | bridge_core::StatusCode::PendingApproval
    ) {
        result["lastActivity"] = json!(m.last_activity);
    }
    if let Some(a) = &m.approval {
        result["approval"] = a.clone()
    }
    if let Some(problem) = m.problem {
        result["error"] = json!(problem)
    }
    result
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Choice {
    option_id: String,
}
async fn decide(
    State(inbox): State<Inbox>,
    Path((id, aid)): Path<(String, String)>,
    Json(choice): Json<Choice>,
) -> Result<Http, Http> {
    inbox
        .mailbox
        .lock()
        .unwrap()
        .decide(&id, &aid, choice.option_id)
        .map_err(status)?;
    Ok(Http::NO_CONTENT)
}
async fn cancel(
    State(inbox): State<Inbox>,
    Path(id): Path<String>,
    Json(_): Json<serde_json::Value>,
) -> Result<Http, Http> {
    inbox.mailbox.lock().unwrap().cancel(&id).map_err(status)?;
    Ok(Http::ACCEPTED)
}
async fn ack(State(inbox): State<Inbox>, Path(id): Path<String>) -> Result<Http, Http> {
    inbox.mailbox.lock().unwrap().ack(&id).map_err(status)?;
    Ok(Http::NO_CONTENT)
}

#[cfg(test)]
mod tests;
