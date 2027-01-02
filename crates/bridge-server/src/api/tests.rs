use super::*;
use axum::body::{to_bytes, Body};
use tower::ServiceExt;

fn router(inbox: Inbox) -> Router {
    super::router(inbox, Default::default())
}

async fn call(
    app: &Router,
    path: &str,
    data: Option<serde_json::Value>,
    expected: Http,
) -> serde_json::Value {
    let mut req = Request::builder().uri(path);
    let body = if let Some(value) = data {
        req = req
            .method("POST")
            .header("content-type", "application/json");
        Body::from(value.to_string())
    } else {
        Body::empty()
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    assert_eq!(res.status(), expected);
    let bytes = to_bytes(res.into_body(), 4096).await.unwrap();
    if bytes.is_empty() {
        return json!(null);
    }
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn reject_browser_origin() {
    let app = router(Inbox::default());
    let req = Request::builder()
        .method("POST")
        .uri("/messages")
        .header("origin", "https://example.org")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), Http::FORBIDDEN);
}

#[tokio::test]
async fn local_round_trip_without_credentials() {
    let inbox = Inbox::default();
    inbox.mailbox.lock().unwrap().bind("s1", "one").unwrap();
    let app = router(inbox.clone());
    call(
        &app,
        "/messages",
        Some(json!({"message":"hi"})),
        Http::BAD_REQUEST,
    )
    .await;
    call(
        &app,
        "/messages",
        Some(json!({"session":"unknown","message":"hi"})),
        Http::NOT_FOUND,
    )
    .await;
    let text = "  你好\n🌏 ";
    let result = call(
        &app,
        "/messages",
        Some(json!({"session":"one","message":text})),
        Http::ACCEPTED,
    )
    .await;
    let id = result["id"].as_str().unwrap();
    let path = format!("/messages/{id}");
    let ack = format!("{path}/ack");
    assert_eq!(call(&app, &path, None, Http::OK).await["status"], "queued");
    assert_eq!(
        inbox.mailbox.lock().unwrap().take_next("s1"),
        Some((id.into(), text.into()))
    );
    assert_eq!(call(&app, &path, None, Http::OK).await["status"], "running");
    call(&app, &ack, Some(json!({})), Http::CONFLICT).await;
    inbox
        .mailbox
        .lock()
        .unwrap()
        .finish(id, Ok("ok".into()))
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            call(&app, &path, None, Http::OK).await,
            json!({"id":id,"status":"completed","reply":"ok","ack":false})
        );
    }
    for _ in 0..2 {
        call(&app, &ack, Some(json!({})), Http::NO_CONTENT).await;
    }
    assert_eq!(call(&app, &path, None, Http::OK).await["ack"], true);
    call(&router(Inbox::default()), &path, None, Http::NOT_FOUND).await;
}

#[tokio::test]
async fn approval_is_scoped_validated_and_single_use() {
    let inbox = Inbox::default();
    let app = router(inbox.clone());
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (id, other, _cancel) = {
        let mut m = inbox.mailbox.lock().unwrap();
        m.bind("s", "a").unwrap();
        let id = m.submit("a", "hello").unwrap();
        let other = m.submit("a", "next").unwrap();
        let (_, _, cancel) = m.claim("s").unwrap();
        assert!(m.permission(&id,json!({"toolCall":{"title":"test"},"options":[{"optionId":"deny","kind":"reject_once"}]}),tx));
        assert!(m.claim("s").is_none());
        (id, other, cancel)
    };
    let path = format!("/messages/{id}");
    let view = call(&app, &path, None, Http::OK).await;
    assert_eq!(view["status"], "pending_approval");
    let aid = view["approval"]["id"].as_str().unwrap();
    let route = format!("{path}/approvals/{aid}");
    let body = Some(json!({"optionId":"deny"}));
    call(
        &app,
        &format!("/messages/{other}/approvals/{aid}"),
        body.clone(),
        Http::CONFLICT,
    )
    .await;
    call(
        &app,
        &route,
        Some(json!({"optionId":"missing"})),
        Http::BAD_REQUEST,
    )
    .await;
    call(&app, &route, body.clone(), Http::NO_CONTENT).await;
    assert_eq!(rx.await.unwrap(), "deny");
    call(&app, &route, body, Http::CONFLICT).await;
    assert_eq!(call(&app, &path, None, Http::OK).await["status"], "running");
}
#[tokio::test]
async fn cancellation_does_not_release_next_before_confirmation() {
    let inbox = Inbox::default();
    let app = router(inbox.clone());
    let (id, _, rx) = {
        let mut m = inbox.mailbox.lock().unwrap();
        m.bind("s", "a").unwrap();
        m.submit("a", "hello").unwrap();
        m.submit("a", "next").unwrap();
        m.claim("s").unwrap()
    };
    let path = format!("/messages/{id}");
    call(
        &app,
        &format!("{path}/cancel"),
        Some(json!({})),
        Http::ACCEPTED,
    )
    .await;
    rx.await.unwrap();
    assert_eq!(
        call(&app, &path, None, Http::OK).await["status"],
        "cancelling"
    );
    let mut m = inbox.mailbox.lock().unwrap();
    assert!(m.claim("s").is_none());
    m.cancelled(&id).unwrap();
    assert_eq!(m.claim("s").unwrap().1, "next");
}
#[tokio::test]
async fn rest_model_respects_desktop_preferences() {
    let inbox = Inbox::default();
    let catalog =
        bridge_core::SessionModels::new(vec!["auto".into(), "hy4.1-flash".into()], None, None);
    inbox
        .mailbox
        .lock()
        .unwrap()
        .bind_session(
            "s",
            "a",
            bridge_core::SessionSource::Manual,
            None,
            Some(catalog),
        )
        .unwrap();
    let app = router(inbox.clone());
    let request = json!({"session":"a","message":"test","model":"auto"});
    call(&app, "/messages", Some(request.clone()), Http::FORBIDDEN).await;
    let result = call(
        &app,
        "/messages",
        Some(json!({"session":"a","message":"test"})),
        Http::ACCEPTED,
    )
    .await;
    let id = result["id"].as_str().unwrap();
    assert_eq!(
        call(&app, &format!("/messages/{id}"), None, Http::OK).await["model"],
        "hy4.1-flash"
    );
    inbox
        .mailbox
        .lock()
        .unwrap()
        .set_allowed_models("s", vec!["auto".into()])
        .unwrap();
    call(&app, "/messages", Some(request), Http::ACCEPTED).await;
}
