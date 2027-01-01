use super::*;
use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use tower::ServiceExt;

fn app(inbox: &Inbox) -> Router {
    crate::api::router(inbox.clone(), Default::default())
}

async fn post(
    app: &Router,
    rpc: Value,
    host: &str,
    version: &str,
    accept: &str,
    origin: bool,
) -> (Http, Value) {
    let mut req = Request::post("/mcp")
        .header("host", host)
        .header("accept", accept)
        .header("mcp-protocol-version", version)
        .header("content-type", "application/json; charset=utf-8");
    if origin {
        req = req.header("origin", "https://example.org");
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(rpc.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), 65536).await.unwrap();
    (
        status,
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        },
    )
}
async fn rpc(app: &Router, method: &str, params: Value) -> Value {
    let req = json!({"jsonrpc":"2.0","id":"r1","method":method,"params":params});
    let (status, body) = post(
        app,
        req,
        "127.0.0.1:12821",
        VERSIONS[0],
        "application/json, text/event-stream",
        false,
    )
    .await;
    assert_eq!(status, Http::OK);
    assert_eq!(body["id"], "r1");
    body
}
async fn tool(app: &Router, name: &str, args: Value) -> Value {
    let res = rpc(app, "tools/call", json!({"name":name,"arguments":args})).await;
    assert_eq!(res["result"]["isError"], false, "{res}");
    let data = &res["result"]["structuredContent"];
    assert_eq!(
        *data,
        serde_json::from_str::<Value>(res["result"]["content"][0]["text"].as_str().unwrap())
            .unwrap()
    );
    data.clone()
}

#[tokio::test]
async fn discovery_negotiation_and_transport() {
    let app = app(&Inbox::default());
    for version in VERSIONS.iter().copied().chain(["future"]) {
        let res=rpc(&app,"initialize",json!({"protocolVersion":version,"capabilities":{},"clientInfo":{"name":"test","version":"1"}})).await;
        assert_eq!(
            res["result"]["protocolVersion"],
            if version == "future" {
                VERSIONS[0]
            } else {
                version
            }
        );
    }
    let notice = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    assert_eq!(
        post(
            &app,
            notice,
            "localhost:12821",
            VERSIONS[1],
            "application/json",
            false
        )
        .await,
        (Http::ACCEPTED, Value::Null)
    );
    let tools = rpc(&app, "tools/list", json!({})).await;
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 8);
    assert_eq!(
        rpc(&app, "unknown", json!({})).await["error"]["code"],
        -32601
    );
    let args = json!({"name":"create_session","arguments":{"cwd":"C:\\test"}});
    assert_eq!(
        rpc(&app, "tools/call", args).await["result"]["isError"],
        true
    );
    let req = json!({"jsonrpc":"2.0","id":1,"method":"ping"});
    for (host, version, accept, origin, expected) in [
        (
            "localhost",
            VERSIONS[0],
            "application/json",
            true,
            Http::FORBIDDEN,
        ),
        (
            "foreign.test",
            VERSIONS[0],
            "application/json",
            false,
            Http::FORBIDDEN,
        ),
        (
            "localhost",
            "bad",
            "application/json",
            false,
            Http::BAD_REQUEST,
        ),
        (
            "localhost",
            VERSIONS[0],
            "text/plain",
            false,
            Http::NOT_ACCEPTABLE,
        ),
    ] {
        assert_eq!(
            post(&app, req.clone(), host, version, accept, origin)
                .await
                .0,
            expected
        )
    }
}

#[tokio::test]
#[ignore = "creates two real WBC sessions in explicitly selected trusted test directories"]
async fn live_project_windows() {
    let a = std::env::var("AGENTBRIDGE_TEST_PROJECT_A").unwrap();
    let b = std::env::var("AGENTBRIDGE_TEST_PROJECT_B").unwrap();
    assert_ne!(
        bridge_acp::normalize_directory(&a).unwrap(),
        bridge_acp::normalize_directory(&b).unwrap()
    );
    // Exercise the MCP handlers without exposing any test sessions on a listening socket.
    let workers = Workers::default();
    let inbox = Inbox::default();
    workers.allow_create.store(true, Ordering::Release);
    let mut sessions = Vec::new();
    for dir in [&a, &b] {
        let result = call(&inbox, &workers, "create_session", &json!({"cwd":dir}))
            .await
            .unwrap();
        assert_eq!(result["cwdStatus"], "checking");
        sessions.push(result);
    }
    workers.allow_create.store(false, Ordering::Release);
    assert!(sessions[0]["id"] != sessions[1]["id"]);
    for session in &sessions {
        let args = json!({"id":session["verificationId"],"waitSeconds":25});
        for _ in 0..3 {
            let result = call(&inbox, &workers, "get_result", &args).await.unwrap();
            match result["status"].as_str() {
                Some("queued" | "running") => continue,
                Some("completed") => break,
                _ => panic!("directory check stalled or failed"),
            }
        }
        let list = call(&inbox, &workers, "list_sessions", &json!({}))
            .await
            .unwrap();
        let s = list["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == session["id"])
            .unwrap();
        assert_eq!(s["cwdStatus"], "verified");
        assert!(s["cwd"] == session["cwd"]);
    }
    let wrong = json!({"session":sessions[0]["id"],"message":"do not send","cwd":b});
    assert!(call(&inbox, &workers, "send_task", &wrong).await.is_err());
    for worker in workers.handles.lock().unwrap().values() {
        worker.abort()
    }
}

#[tokio::test]
async fn project_scoped_workflow() {
    let inbox = Inbox::default();
    let api = app(&inbox);
    let cwd = bridge_acp::normalize_directory(std::env::current_dir().unwrap().to_str().unwrap())
        .unwrap();
    let other = std::env::current_dir()
        .unwrap()
        .parent()
        .unwrap()
        .display()
        .to_string();
    let first = inbox
        .mailbox
        .lock()
        .unwrap()
        .bind_project(
            "s",
            "alias",
            bridge_core::SessionSource::Mcp,
            Some(cwd.clone()),
        )
        .unwrap()
        .unwrap();
    let list = tool(&api, "list_sessions", json!({})).await;
    assert_eq!(list["sessions"][0]["verificationId"], first);
    assert_eq!(list["sessions"][0]["cwd"], cwd);
    let args = json!({"session":"alias","message":"only in A","cwd":cwd});
    assert_eq!(
        rpc(
            &api,
            "tools/call",
            json!({"name":"send_task","arguments":args})
        )
        .await["result"]["isError"],
        true
    );
    {
        let mut m = inbox.mailbox.lock().unwrap();
        m.claim("s").unwrap();
        m.finish_prompt(&first, Ok(cwd.clone()), true).unwrap();
    }
    assert_eq!(
        rpc(
            &api,
            "tools/call",
            json!({"name":"send_task","arguments":{"session":"s","message":"wrong","cwd":other}})
        )
        .await["result"]["isError"],
        true
    );
    assert_eq!(tool(&api, "send_task", args).await["status"], "queued");
    assert_eq!(
        rpc(
            &api,
            "tools/call",
            json!({"name":"create_session","arguments":{}})
        )
        .await["error"]["code"],
        -32602
    );
}

#[tokio::test]
async fn mailbox_lifecycle_and_privacy() {
    let inbox = Inbox::default();
    let app = app(&inbox);
    {
        let mut m = inbox.mailbox.lock().unwrap();
        m.bind("one", "alpha").unwrap();
        m.bind("other", "hidden").unwrap();
        m.retry("other", 1);
    }
    let sent = tool(
        &app,
        "send_task",
        json!({"session":"alpha","message":"私密正文"}),
    )
    .await;
    let id = sent["id"].as_str().unwrap();
    let list = tool(&app, "list_sessions", json!({})).await;
    assert_eq!(
        list["sessions"],
        json!([{"id":"one","alias":"alpha","source":"manual","busy":false,"paused":false,"queued":1,
        "cwd":null,"reportedCwd":null,"cwdStatus":"unknown","verificationId":null}])
    );
    assert!(!list.to_string().contains("私密正文"));
    assert_eq!(
        tool(&app, "get_result", json!({"id":id,"waitSeconds":0})).await["status"],
        "queued"
    );
    let invalid = rpc(
        &app,
        "tools/call",
        json!({"name":"get_result","arguments":{"id":id,"waitSeconds":26}}),
    )
    .await;
    assert_eq!(invalid["error"]["code"], -32602);
    let (_mid, _, _cancel) = inbox.mailbox.lock().unwrap().claim("one").unwrap();
    let finish = async {
        sleep(Duration::from_millis(5)).await;
        inbox
            .mailbox
            .lock()
            .unwrap()
            .finish(id, Ok("完成".into()))
            .unwrap();
    };
    let (view, ()) = tokio::join!(
        tool(&app, "get_result", json!({"id":id,"waitSeconds":1})),
        finish
    );
    assert_eq!(view["reply"], "完成");
    assert!(view.get("text").is_none());
    for _ in 0..2 {
        assert_eq!(
            tool(&app, "ack_result", json!({"id":id})).await["ack"],
            true
        );
    }
    assert_eq!(
        tool(&app, "get_result", json!({"id":id})).await["ack"],
        true
    );
}

#[tokio::test]
async fn approval_once_and_confirmed_cancellation() {
    let inbox = Inbox::default();
    let app = app(&inbox);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (id, cancel) = {
        let mut m = inbox.mailbox.lock().unwrap();
        m.bind("s", "agent").unwrap();
        m.submit("s", "task").unwrap();
        let (id, _, cancel) = m.claim("s").unwrap();
        assert!(m.permission(
            &id,
            json!({"toolCall":{"title":"test"},"options":[{"optionId":"deny"}]}),
            tx
        ));
        (id, cancel)
    };
    let view = tool(&app, "get_result", json!({"id":id})).await;
    assert_eq!(view["status"], "pending_approval");
    let args = json!({"id":id,"approvalId":view["approval"]["id"],"optionId":"deny"});
    assert_eq!(
        tool(&app, "handle_approval", args.clone()).await["accepted"],
        true
    );
    assert_eq!(rx.await.unwrap(), "deny");
    assert_eq!(
        rpc(
            &app,
            "tools/call",
            json!({"name":"handle_approval","arguments":args})
        )
        .await["result"]["isError"],
        true
    );
    assert_eq!(
        tool(&app, "cancel_task", json!({"id":id})).await["status"],
        "cancelling"
    );
    cancel.await.unwrap();
    inbox.mailbox.lock().unwrap().cancelled(&id).unwrap();
    assert_eq!(
        tool(&app, "get_result", json!({"id":id})).await["status"],
        "cancelled"
    );
}

#[tokio::test]
async fn invalid_or_idless_calls_cannot_enqueue() {
    let inbox = Inbox::default();
    inbox.mailbox.lock().unwrap().bind("s", "agent").unwrap();
    let app = app(&inbox);
    let req = json!({"jsonrpc":"2.0","method":"tools/call","params":{"name":"send_task","arguments":{"session":"s","message":"task"}}});
    assert_eq!(
        post(
            &app,
            req,
            "localhost",
            VERSIONS[0],
            "application/json",
            false
        )
        .await
        .0,
        Http::BAD_REQUEST
    );
    for args in [
        json!({"message":"task"}),
        json!({"session":"s","message":"   "}),
        json!({"session":"s","message":"task","extra":1}),
    ] {
        assert_eq!(
            rpc(
                &app,
                "tools/call",
                json!({"name":"send_task","arguments":args})
            )
            .await["error"]["code"],
            -32602
        );
    }
    assert!(inbox.mailbox.lock().unwrap().claim("s").is_none());
}
