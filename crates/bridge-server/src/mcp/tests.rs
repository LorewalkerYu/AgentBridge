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
async fn disabled_tools_are_hidden_and_cannot_be_called_from_a_cached_list() {
    let inbox = Inbox::default();
    inbox.mailbox.lock().unwrap().bind("one", "alpha").unwrap();
    let workers = Arc::new(Workers::default());
    let app = crate::api::router(inbox.clone(), workers.clone());
    let catalog = workers.tools.lock().unwrap().catalog();
    assert_eq!(catalog.len(), 10);
    assert_eq!(
        catalog
            .iter()
            .filter(|tool| tool["enabled"] == true)
            .count(),
        9
    );
    assert_eq!(
        tool(&app, "list_sessions", json!({})).await["canCreate"],
        false
    );
    workers
        .tools
        .lock()
        .unwrap()
        .set("create_session", true)
        .unwrap();
    assert_eq!(
        tool(&app, "list_sessions", json!({})).await["canCreate"],
        true
    );
    let all = rpc(&app, "tools/list", json!({})).await;
    let all = all["result"]["tools"].as_array().unwrap();
    assert_eq!(all.len(), 10);
    for entry in &catalog {
        let name = entry["name"].as_str().unwrap();
        assert!(all.iter().any(|tool| tool["name"] == name));
        workers.tools.lock().unwrap().set(name, false).unwrap();
        let list = rpc(&app, "tools/list", json!({})).await;
        assert!(list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["name"] != name));
        let mut args = json!({});
        for key in TOOLS.iter().find(|t| t.name == name).unwrap().required {
            args[*key] = json!("alpha");
        }
        let denied = rpc(&app, "tools/call", json!({"name":name,"arguments":args})).await;
        assert_eq!(denied["result"]["isError"], true, "{name}: {denied}");
        assert!(denied["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("已关闭"));
    }
    assert_eq!(
        rpc(&app, "tools/list", json!({})).await["result"]["tools"],
        json!([])
    );
    workers
        .tools
        .lock()
        .unwrap()
        .set("list_sessions", true)
        .unwrap();
    let list = tool(&app, "list_sessions", json!({})).await;
    assert_eq!(list["sessions"][0]["queued"], 0);
    assert_eq!(list["canCreate"], false);
    workers
        .tools
        .lock()
        .unwrap()
        .set("send_task", true)
        .unwrap();
    assert_eq!(
        tool(&app, "send_task", json!({"session":"alpha","message":"ok"})).await["status"],
        "queued"
    );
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
    let tools = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 9);
    assert!(tools.iter().all(|t| t["name"] != "create_session"));
    for (name, read_only, args) in [
        ("list_models", true, json!(["session"])),
        ("set_model", false, json!(["session", "model"])),
    ] {
        let descriptor = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(descriptor["annotations"]["readOnlyHint"], read_only);
        assert_eq!(descriptor["inputSchema"]["required"], args);
    }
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
    workers
        .tools
        .lock()
        .unwrap()
        .set("create_session", true)
        .unwrap();
    let mut sessions = Vec::new();
    for dir in [&a, &b] {
        let result = call(&inbox, &workers, "create_session", &json!({"cwd":dir}))
            .await
            .unwrap();
        assert_eq!(result["cwdStatus"], "checking");
        sessions.push(result);
    }
    workers
        .tools
        .lock()
        .unwrap()
        .set("create_session", false)
        .unwrap();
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
        "allowedModels":null,"defaultModel":null,"approvalMessageId":null,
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
    assert_eq!(inbox.mailbox.lock().unwrap().session_counts(), (1, 1));
    let next = inbox.mailbox.lock().unwrap().submit("s", "later").unwrap();
    let waiting = tool(&app, "get_result", json!({"id":next,"waitSeconds":1})).await;
    assert_eq!(waiting["status"], "queued");
    assert_eq!(waiting["blockedByApproval"], id);
    assert!(waiting.get("approval").is_none());
    let list = tool(&app, "list_sessions", json!({})).await;
    assert_eq!(list["sessions"][0]["approvalMessageId"], id);
    assert!(!list.to_string().contains("deny"));
    let snapshot = json!(&*inbox.mailbox.lock().unwrap());
    assert_eq!(
        snapshot["sessions"][0]["messages"][0]["approval"],
        view["approval"]
    );
    assert!(view["lastActivity"].as_u64().is_some());
    let args = json!({"id":id,"approvalId":view["approval"]["id"],"optionId":"deny"});
    assert_eq!(
        tool(&app, "handle_approval", args.clone()).await["accepted"],
        true
    );
    assert_eq!(rx.await.unwrap(), "deny");
    assert_eq!(inbox.mailbox.lock().unwrap().session_counts(), (1, 0));
    let waiting = tool(&app, "get_result", json!({"id":next,"waitSeconds":0})).await;
    assert!(waiting.get("blockedByApproval").is_none());
    assert!(
        tool(&app, "list_sessions", json!({})).await["sessions"][0]["approvalMessageId"].is_null()
    );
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
#[tokio::test]
#[ignore = "creates one temporary WBC session and switches models without prompting"]
async fn live_model_tools() {
    let dir = std::env::var("AGENTBRIDGE_TEST_PROJECT_A").unwrap();
    let client = bridge_acp::Client::create(&dir).await.unwrap();
    let id = client.session().to_owned();
    let inbox = Inbox::default();
    let workers = Workers::default();
    // Use the production worker without sending a directory query or any task.
    let models = bridge_core::SessionModels::new(
        client.models().available.clone(),
        client.models().current.clone(),
        Some(vec!["hy4.1-flash".into(), "auto".into()]),
    );
    inbox
        .mailbox
        .lock()
        .unwrap()
        .bind_session(
            &id,
            "test",
            bridge_core::SessionSource::Mcp,
            None,
            Some(models),
        )
        .unwrap();
    let worker = Workers::spawn_worker(inbox.clone(), client);
    let args = json!({"session":"test"});
    let view = call(&inbox, &workers, "list_models", &args).await.unwrap();
    assert_eq!(view["allowedModels"], json!(["hy4.1-flash", "auto"]));
    for model in ["auto", "hy4.1-flash"] {
        let set = call(
            &inbox,
            &workers,
            "set_model",
            &json!({"session":"test","model":model}),
        )
        .await
        .unwrap();
        assert_eq!(set["currentModel"], model);
        assert_eq!(set["defaultModel"], model);
        assert_eq!(
            call(&inbox, &workers, "list_models", &args).await.unwrap(),
            set
        );
    }
    worker.abort();
    let _ = worker.await;
    let loaded = bridge_acp::Client::connect(id, Some(&dir)).await.unwrap();
    assert_eq!(loaded.models().current.as_deref(), Some("hy4.1-flash"));
}

#[tokio::test]
async fn independent_model_tools_and_single_turn_override() {
    let inbox = Inbox::default();
    let app = app(&inbox);
    let catalog = vec!["a".to_string(), "b".into(), "hidden".into()];
    let allowed = vec!["a".to_string(), "b".into()];
    for id in ["one", "two"] {
        let models = bridge_core::SessionModels::new(
            catalog.clone(),
            Some("hidden".into()),
            Some(allowed.clone()),
        );
        inbox
            .mailbox
            .lock()
            .unwrap()
            .bind_session(
                id,
                &format!("{id}-alias"),
                bridge_core::SessionSource::Mcp,
                None,
                Some(models),
            )
            .unwrap();
    }
    let list = tool(&app, "list_models", json!({"session":"one-alias"})).await;
    assert_eq!(list["allowedModels"], json!(allowed));
    assert_eq!(list["defaultModel"], "a");
    assert!(!list.to_string().contains("hidden"));
    for args in [
        json!({"session":"one","model":"hidden"}),
        json!({"session":"other","model":"a"}),
    ] {
        let r = rpc(
            &app,
            "tools/call",
            json!({"name":"set_model","arguments":args}),
        )
        .await;
        assert_eq!(r["result"]["isError"], true);
    }
    for args in [
        json!({"session":"one"}),
        json!({"session":"one","model":" "}),
        json!({"session":"one","model":"b","allowedModels":["b"]}),
    ] {
        let r = rpc(
            &app,
            "tools/call",
            json!({"name":"set_model","arguments":args}),
        )
        .await;
        assert_eq!(r["error"]["code"], -32602);
    }
    let change = tool(
        &app,
        "set_model",
        json!({"session":"one-alias","model":"b"}),
    );
    let worker = async {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let wake = inbox.wake.notified();
                if inbox.mailbox.lock().unwrap().pending_model("one").is_some() {
                    break;
                }
                wake.await;
            }
        })
        .await
        .unwrap();
        let mut m = inbox.mailbox.lock().unwrap();
        assert!(m.request_model("one", "a").is_err());
        assert!(m.submit("one", "during change").is_err());
        assert!(m.set_allowed_models("one", vec!["a".into()]).is_err());
        assert_eq!(m.list_models("one").unwrap()["defaultModel"], "a");
        let snapshot = json!(&*m);
        assert_eq!(
            snapshot["sessions"][0]["models"]["change"],
            json!({"model":"b"})
        );
        m.refresh_models("one", catalog, Some("b".into()));
        m.finish_model_change("one", true);
    };
    let (confirmed, ()) = tokio::join!(change, worker);
    assert_eq!(confirmed["currentModel"], "b");
    assert_eq!(confirmed["defaultModel"], "b");
    assert_eq!(confirmed["configuredDefaultModel"], "a");
    assert_eq!(
        tool(&app, "list_models", json!({"session":"two"})).await["defaultModel"],
        "a"
    );
    let mut m = inbox.mailbox.lock().unwrap();
    let mut rx = m.request_model("one", "a").unwrap();
    m.finish_model_change("one", false);
    assert!(rx.try_recv().unwrap().is_err());
    assert_eq!(m.connected_sessions()[0]["defaultModel"], "b");
    for (mid, expected) in [
        (m.submit_mcp("one", "explicit", Some("a")).unwrap(), "a"),
        (m.submit_mcp("one", "implicit", None).unwrap(), "b"),
        (m.enqueue("one", "desktop", true).unwrap(), "a"),
        (m.submit_model("one", "rest", None).unwrap(), "a"),
    ] {
        assert_eq!(m.get(&mid).unwrap().model.as_deref(), Some(expected));
    }
    assert!(m.request_model("one", "a").is_err());
    m.set_allowed_models("one", allowed).unwrap();
    assert_eq!(m.list_models("one").unwrap()["defaultModel"], "a");
    let mut reset = m.request_model("two", "b").unwrap();
    m.refresh_models("two", vec!["a".into(), "b".into()], Some("b".into()));
    m.finish_model_change("two", true);
    assert_eq!(reset.try_recv().unwrap().unwrap()["defaultModel"], "b");
    m.retry("two", 1);
    m.retry("two", 0);
    assert_eq!(m.list_models("two").unwrap()["defaultModel"], "a");
    let mut rx = m.request_model("two", "b").unwrap();
    m.disconnect("two");
    assert!(rx.try_recv().is_err());
    assert!(m.list_models("two").is_err());
}

#[tokio::test]
async fn models_are_scoped_to_the_session_and_checked_at_dispatch() {
    let inbox = Inbox::default();
    let app = app(&inbox);
    let catalog = vec![
        "auto".to_string(),
        "hy4.1-flash".into(),
        "hy4.1-flash-paid".into(),
    ];
    inbox
        .mailbox
        .lock()
        .unwrap()
        .bind_session(
            "s",
            "alias",
            bridge_core::SessionSource::Mcp,
            None,
            Some(bridge_core::SessionModels::new(
                catalog,
                Some("auto".into()),
                None,
            )),
        )
        .unwrap();
    let list = tool(&app, "list_sessions", json!({})).await;
    let session = &list["sessions"][0];
    assert_eq!(
        session["allowedModels"],
        json!(["hy4.1-flash", "hy4.1-flash-paid"])
    );
    assert_eq!(session["defaultModel"], "hy4.1-flash");
    for model in ["auto", "hy4.1-flash-other"] {
        let result=rpc(&app,"tools/call",json!({"name":"send_task","arguments":{"session":"alias","message":"blocked","model":model}})).await;
        assert_eq!(result["result"]["isError"], true);
    }
    let sent = tool(
        &app,
        "send_task",
        json!({"session":"alias","message":"task","model":"hy4.1-flash-paid"}),
    )
    .await;
    let mut m = inbox.mailbox.lock().unwrap();
    let (mid, _, _) = m.claim("s").unwrap();
    assert_eq!(sent["id"], mid);
    assert_eq!(m.dispatch_model("s", &mid).unwrap(), "hy4.1-flash-paid");
    assert!(m.set_allowed_models("s", vec!["bogus".into()]).is_err());
    m.set_allowed_models("s", vec!["hy4.1-flash".into()])
        .unwrap();
    assert!(m.dispatch_model("s", &mid).is_err());
}
