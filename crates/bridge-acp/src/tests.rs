use super::*;

#[tokio::test]
async fn directory_evidence_requires_matching_session_and_command() {
    for (sid, status, cmd, expected) in [
        ("s1", "completed", "node -p 'process.cwd()'", true),
        ("s2", "completed", "node -p 'process.cwd()'", false),
        ("s1", "pending", "node -p 'process.cwd()'", false),
        ("s1", "completed", "echo pretend", false),
    ] {
        let event = json!({"method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"tool_call","status":status,"rawInput":{"command":cmd}}}});
        let input = format!("{}\n{}\n", event, end());
        let (_, reply) = exchange(
            &mut input.as_bytes(),
            &mut Vec::new(),
            1,
            "session/prompt",
            json!({}),
            "s1",
            None,
        )
        .await
        .unwrap();
        assert_eq!(reply.ran_directory_query, expected);
    }
}

#[test]
fn project_directory_must_exist_and_be_absolute() {
    let root = env::current_dir().unwrap();
    let norm = normalize_directory(root.to_str().unwrap()).unwrap();
    assert_eq!(normalize_directory(&norm).unwrap(), norm);
    assert!(normalize_directory("").is_err());
    assert!(normalize_directory(".").is_err());
    assert!(normalize_directory(root.join("Cargo.toml").to_str().unwrap()).is_err());
    assert!(normalize_directory(root.join("not-a-directory-48332").to_str().unwrap()).is_err());
    #[cfg(windows)]
    {
        assert!(norm.as_bytes()[0].is_ascii_lowercase());
        assert!(!norm.starts_with(r"\\?\"));
        for bad in [
            r"\\host\share",
            r"C:relative",
            r"\\.\device",
            r"C:\%PATH%",
            r"C:\a & echo",
            r"C:\a!b",
        ] {
            assert!(normalize_directory(bad).is_err());
        }
    }
}

#[test]
fn desktop_cli_searches_current_and_legacy_installations_before_path() {
    let base = env::temp_dir();
    let local = base.join("Local");
    let system = base.join("Program Files");
    let custom = base.join("custom bin");
    let paths = env::join_paths([&custom]).unwrap();
    let candidates = cli_candidates(Some(local.clone()), Some(system.clone()), &paths);
    assert_eq!(
        candidates.collect::<Vec<_>>(),
        [
            local.join("Programs/WorkBuddy Code CN/bin/buddycn.cmd"),
            local.join("Programs/CodeBuddy CN/bin/buddycn.cmd"),
            system.join("WorkBuddy Code CN/bin/buddycn.cmd"),
            system.join("CodeBuddy CN/bin/buddycn.cmd"),
            custom.join("buddycn.cmd"),
        ]
    );
}

#[test]
fn desktop_cli_skips_relative_path_entries_even_without_local_app_data() {
    let custom = env::temp_dir().join("custom bin");
    let paths = env::join_paths([
        PathBuf::new(),
        PathBuf::from("."),
        PathBuf::from("bin"),
        custom.clone(),
    ])
    .unwrap();
    assert_eq!(
        cli_candidates(None, None, &paths).collect::<Vec<_>>(),
        [custom.join("buddycn.cmd")]
    );
    assert!(cli_candidates(None, None, OsStr::new("")).next().is_none());
}

fn chunk(sid: &str, kind: &str, text: &str) -> Value {
    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":kind,"text":text}}}})
}
async fn run(method: &str, frames: Vec<Value>) -> io::Result<(Value, String)> {
    let input = frames
        .into_iter()
        .map(|f| format!("{f}\n"))
        .collect::<String>();
    let mut output = Vec::new();
    let result = rpc(
        &mut input.as_bytes(),
        &mut output,
        1,
        method,
        json!({"sessionId":"s1"}),
        "s1",
    )
    .await;
    let sent: Value =
        serde_json::from_slice(output.split(|b| *b == b'\n').next().unwrap()).unwrap();
    assert_eq!(sent["method"], method);
    assert_eq!(sent["params"]["sessionId"], "s1");
    result
}
fn end() -> Value {
    json!({"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}})
}
#[tokio::test]
async fn prompt_appends_per_session() {
    let (_, body) = run(
        "session/prompt",
        vec![
            chunk("s1", "text", "你"),
            chunk("s1", "text", "好\n"),
            end(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(body, "你好\n");
}
#[tokio::test]
async fn ignores_other_sessions_and_non_text() {
    let (_, body) = run(
        "session/prompt",
        vec![
            chunk("other", "text", "noise"),
            chunk("s1", "image", "xxx"),
            chunk("s1", "text", "ok"),
            end(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(body, "ok");
}
#[tokio::test]
async fn wrong_request_id_is_ignored() {
    let (result, _) = run("session/prompt", vec![json!({"id":99,"result":{}}), end()])
        .await
        .unwrap();
    assert_eq!(result["stopReason"], "end_turn");
}
#[tokio::test]
async fn load_does_not_collect_history() {
    let (_, body) = run(
        "session/load",
        vec![chunk("s1", "text", "history"), json!({"id":1,"result":{}})],
    )
    .await
    .unwrap();
    assert!(body.is_empty());
}
#[tokio::test]
async fn rpc_error_returns_err() {
    assert!(run(
        "session/prompt",
        vec![json!({"id":1,"error":{"code":-32603}})]
    )
    .await
    .is_err())
}
#[tokio::test]
async fn eof_returns_err() {
    assert!(run("session/prompt", vec![]).await.is_err())
}
#[tokio::test]
async fn permission_never_approved() {
    let mut out = vec![];
    let input = b"{\"id\":1,\"method\":\"session/request_permission\"}\n";
    let err = rpc(
        &mut input.as_slice(),
        &mut out,
        1,
        "session/prompt",
        json!({}),
        "s1",
    )
    .await
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    let response: Value =
        serde_json::from_slice(out.split(|b| *b == b'\n').nth(1).unwrap()).unwrap();
    assert_eq!(response["result"]["outcome"]["outcome"], "cancelled");
}

#[tokio::test]
async fn explicit_choice_is_correlated_to_permission_rpc() {
    let (_tx, cancel) = oneshot::channel();
    let mut out = vec![];
    let input = format!(
        "{}\n{}\n",
        json!({"id":"ask","method":"session/request_permission","params":{"sessionId":"s1"}}),
        end()
    );
    let choice = |_: Value, tx: oneshot::Sender<String>| tx.send("reject".into()).is_ok();
    exchange(
        &mut input.as_bytes(),
        &mut out,
        1,
        "session/prompt",
        json!({}),
        "s1",
        Some(Control {
            activity: &|| {},
            cancel,
            permission: &choice,
        }),
    )
    .await
    .unwrap();
    let response: Value =
        serde_json::from_slice(out.split(|b| *b == b'\n').nth(1).unwrap()).unwrap();
    assert_eq!(response["id"], "ask");
    assert_eq!(response["result"]["outcome"]["optionId"], "reject");
}
#[tokio::test]
async fn cancel_notification_is_scoped_to_session() {
    let (tx, cancel) = oneshot::channel();
    tx.send(()).unwrap();
    let mut out = vec![];
    let input = format!("{}\n", json!({"id":1,"result":{"stopReason":"cancelled"}}));
    exchange(
        &mut input.as_bytes(),
        &mut out,
        1,
        "session/prompt",
        json!({}),
        "s1",
        Some(Control {
            activity: &|| {},
            cancel,
            permission: &|_, _| false,
        }),
    )
    .await
    .unwrap();
    let request: Value =
        serde_json::from_slice(out.split(|b| *b == b'\n').nth(1).unwrap()).unwrap();
    assert_eq!(request["method"], "session/cancel");
    assert_eq!(request["params"]["sessionId"], "s1");
}

#[tokio::test(start_paused = true)]
async fn response_deadlines_use_session_activity() {
    for (input, secs) in [
        (String::new(), 120),
        (format!("{}\n", chunk("other", "text", "ignore")), 120),
        (format!("{}\n", chunk("s1", "text", "partial")), 300),
    ] {
        let (mut reader, mut upstream) = tokio::io::duplex(1024);
        upstream.write_all(input.as_bytes()).await.unwrap();
        let start = tokio::time::Instant::now();
        let err = rpc(
            &mut BufReader::new(&mut reader),
            &mut Vec::new(),
            1,
            "session/prompt",
            json!({}),
            "s1",
        )
        .await
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(start.elapsed(), Duration::from_secs(secs));
    }
}
#[test]
fn models_from_wbc_and_acp_config_options() {
    let parsed = Models::parse(
        &json!({"models":{"currentModelId":"a","availableModels":[{"modelId":"a"},{"modelId":"a"},{"modelId":""},{"modelId":"b"}]}}),
    );
    assert_eq!(parsed.available, ["a", "b"]);
    assert_eq!(parsed.current.as_deref(), Some("a"));
    let fallback = Models::parse(
        &json!({"configOptions":[{"id":"model","currentValue":"c","options":[{"value":"c"}]}]}),
    );
    assert_eq!(fallback.available, ["c"]);
    assert_eq!(fallback.current.as_deref(), Some("c"));
    assert!(Models::parse(&json!({})).available.is_empty());
}
#[tokio::test]
async fn activity_only_tracks_current_session_updates() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (_tx, cancel) = oneshot::channel();
    let updates = AtomicUsize::new(0);
    let input = format!(
        "{}\n{}\n{}\n",
        chunk("other", "text", "ignored"),
        chunk("s1", "text", "hi"),
        end()
    );
    exchange(
        &mut input.as_bytes(),
        &mut Vec::new(),
        1,
        "session/prompt",
        json!({}),
        "s1",
        Some(Control {
            cancel,
            permission: &|_, _| false,
            activity: &|| {
                updates.fetch_add(1, Ordering::Relaxed);
            },
        }),
    )
    .await
    .unwrap();
    assert_eq!(updates.load(Ordering::Relaxed), 1);
}
