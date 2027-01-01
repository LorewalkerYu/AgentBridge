use bridge_core::{Mailbox, StatusCode};

#[test]
fn explicit_target_and_unknown_alias() {
    let mut m = Mailbox::default();
    m.bind("s1", "alpha").unwrap();
    assert!(m.submit("missing", "x").is_err()); // 未知目标
    let id = m.submit("alpha", "hello").unwrap(); // 显式目标
    assert!(m.get(&id).is_ok());
}

#[test]
fn sessions_are_isolated() {
    let mut m = Mailbox::default();
    m.bind("s1", "a").unwrap();
    m.bind("s2", "b").unwrap();
    let id1 = m.submit("a", "for-a").unwrap();
    let id2 = m.submit("b", "for-b").unwrap();
    assert_ne!(id1, id2); // 全局唯一
    let (got, body) = m.take_next("s1").unwrap();
    assert_eq!(got, id1);
    assert_eq!(body, "for-a");
    assert_eq!(m.get(&id2).unwrap().status, StatusCode::Queued); // 不受 s1 影响
}

#[test]
fn serial_delivery_within_session() {
    let mut m = Mailbox::default();
    m.bind("s1", "a").unwrap();
    let id1 = m.submit("a", "first").unwrap();
    let id2 = m.submit("a", "second").unwrap();
    let (got, body) = m.take_next("s1").unwrap();
    assert_eq!((got, body), (id1.clone(), "first".to_string()));
    assert!(m.take_next("s1").is_none()); // 正在执行时不派发下一条
    m.finish(&id1, Ok("done".into())).unwrap();
    m.submit("a", "third").unwrap();
    assert_eq!(m.take_next("s1"), Some((id2, "second".into())));
}

#[test]
fn ack_lifecycle() {
    let mut m = Mailbox::default();
    m.bind("s1", "a").unwrap();
    let id = m.submit("a", "msg").unwrap();
    let (got, _) = m.take_next("s1").unwrap();
    assert_eq!(got, id);
    assert!(m.ack(&id).is_err()); // 未完成不可确认
    m.finish(&id, Ok("reply".into())).unwrap();
    let msg = m.get(&id).unwrap();
    assert_eq!(msg.status, StatusCode::Completed);
    assert_eq!(msg.reply.as_deref(), Some("reply"));
    m.ack(&id).unwrap();
    assert!(m.get(&id).unwrap().ack);
    m.ack(&id).unwrap(); // 重复确认
}

#[test]
fn failure_and_errors() {
    let mut m = Mailbox::default();
    m.bind("s1", "a").unwrap();
    let id = m.submit("a", "msg").unwrap();
    let (got, _) = m.take_next("s1").unwrap();
    assert_eq!(got, id);
    m.finish(&id, Err(())).unwrap();
    assert_eq!(m.get(&id).unwrap().status, StatusCode::Failed);
    assert_eq!(m.get("nope").unwrap_err(), bridge_core::Error::NotFound);
}

#[test]
fn disconnect_stops_delivery_without_losing_completed_replies() {
    let mut m = Mailbox::default();
    m.bind("s1", "alpha").unwrap();
    let done = m.submit("alpha", "done").unwrap();
    m.take_next("s1").unwrap();
    m.finish(&done, Ok("ok".into())).unwrap();
    let first = m.submit("alpha", "one").unwrap();
    let next = m.submit("alpha", "two").unwrap();
    m.take_next("s1").unwrap();
    m.disconnect("s1");
    for id in [first, next] {
        assert_eq!(m.get(&id).unwrap().status, StatusCode::Failed);
    }
    assert!(m.take_next("s1").is_none());
    assert!(m.submit("alpha", "three").is_err());
    assert_eq!(m.get(&done).unwrap().reply.as_deref(), Some("ok"));
}

#[test]
fn workspace_controls_preserve_history_and_fifo() {
    let mut m = Mailbox::default();
    m.bind("s", "a").unwrap();
    let id = m.enqueue("s", "manual", true).unwrap();
    m.take_next("s").unwrap();
    let waiting = m.submit("a", "http").unwrap();
    m.queue("s", "pause", None).unwrap();
    assert!(m.queue("s", "remove", Some(&id)).is_err());
    m.finish(&id, Ok("ok".into())).unwrap();
    assert!(m.take_next("s").is_none());
    m.queue("s", "remove", Some(&waiting)).unwrap();
    assert_eq!(m.get(&waiting).unwrap().status, StatusCode::Cancelled);
    m.rename("s", "new").unwrap();
    assert!(m.submit("a", "x").is_err());
    m.submit("new", "2").unwrap();
    m.queue("s", "resume", None).unwrap();
    assert_eq!(m.take_next("s").unwrap().1, "2");
    m.disconnect("s");
    m.bind("s", "new").unwrap();
    assert!(m.get(&id).unwrap().manual);
    assert_eq!(m.get(&id).unwrap().text, "manual");
    assert!(!m.get(&waiting).unwrap().manual);
    assert!(m.take_next("s").is_none());
}

#[test]
fn reconnect_rejects_new_work_and_preserves_paused_queue() {
    let mut m = Mailbox::default();
    m.bind("s", "a").unwrap();
    m.queue("s", "pause", None).unwrap();
    let id = m.submit("a", "waiting").unwrap();
    m.retry("s", 1);
    assert!(m.submit("a", "not admitted").is_err());
    assert!(m.bind("s", "a").is_err());
    m.retry("s", 0);
    assert!(m.claim("s").is_none());
    m.queue("s", "resume", None).unwrap();
    assert_eq!(m.claim("s").unwrap().0, id);
    m.failed(&id, "timeout");
    m.disconnect("s");
    m.bind("s", "a").unwrap();
    assert!(m.claim("s").is_none());
}
#[test]
fn project_checks_block_delivery_and_repeat_before_retrying_queued_work() {
    use bridge_core::{Mailbox, SessionSource};
    let dir = std::env::current_dir().unwrap().display().to_string();
    let other = std::env::temp_dir().display().to_string();
    let mut m = Mailbox::default();
    let first = m
        .bind_project("one", "A", SessionSource::Mcp, Some(dir.clone()))
        .unwrap()
        .unwrap();
    assert_eq!(m.connected_sessions()[0]["cwdStatus"], "checking");
    assert!(m.submit("A", "before check").is_err());
    assert_eq!(m.claim("one").unwrap().0, first);
    m.finish_prompt(&first, Ok(other.clone()), true).unwrap();
    assert_eq!(m.connected_sessions()[0]["cwdStatus"], "mismatch");
    assert!(m.enqueue("A", "manual", true).is_err());
    assert!(m.check_target("A", Some(&dir)).is_err());
    let check = m.verify_directory("A", false).unwrap();
    assert_eq!(m.claim("one").unwrap().0, check);
    m.finish_prompt(&check, Ok(dir.clone()), true).unwrap();
    assert!(m.check_target("A", None).is_err());
    assert_eq!(m.connected_sessions()[0]["cwdStatus"], "verified");
    assert!(m.check_target("A", Some(&other)).is_err());
    assert!(m.check_target("one", Some(&dir)).is_ok());
    let task = m.submit("A", "after check").unwrap();
    m.retry("one", 1);
    m.retry("one", 0);
    let next = m.claim("one").unwrap().0;
    assert_ne!(next, task);
    // A plausible text-only response is insufficient without a completed tool call.
    m.finish(&next, Ok(dir.clone())).unwrap();
    assert!(m.claim("one").is_none());
    assert_eq!(m.connected_sessions()[0]["cwdStatus"], "unconfirmed");
    m.verify_directory("A", true).unwrap();
    let retry = m.claim("one").unwrap().0;
    m.finish_prompt(&retry, Ok(dir.clone()), true).unwrap();
    assert_eq!(m.claim("one").unwrap().0, task);
    m.disconnect("one");
    let state = serde_json::to_value(&m).unwrap();
    assert!(state["sessions"][0]["reportedCwd"].is_null());
    assert_eq!(state["sessions"][0]["cwd"], dir);
}

#[test]
fn cancelled_checks_do_not_unlock_scoped_sessions_or_change_legacy_bindings() {
    use bridge_core::{Mailbox, SessionSource};
    let dir = std::env::current_dir().unwrap().display().to_string();
    let mut m = Mailbox::default();
    let id = m
        .bind_project("s", "A", SessionSource::Manual, Some(dir.clone()))
        .unwrap()
        .unwrap();
    m.cancel(&id).unwrap();
    assert!(m.submit("A", "wait").is_err());
    m.verify_directory("s", true).unwrap();
    m.queue("s", "clear", None).unwrap();
    let check = m.verify_directory("s", true).unwrap();
    let (_, _, _cancel) = m.claim("s").unwrap();
    m.cancel(&check).unwrap();
    m.cancelled(&check).unwrap();
    assert!(m.submit("A", "wait").is_err());
    m.disconnect("s");
    m.bind("s", "A").unwrap();
    assert!(m.claim("s").is_none());
    let mid = m.verify_directory("s", true).unwrap();
    m.claim("s").unwrap();
    m.finish_prompt(&mid, Ok(dir.clone()), true).unwrap();
    let s = &m.connected_sessions()[0];
    assert_eq!(s["cwdStatus"], "reported");
    assert!(s["cwd"].is_null());
    assert_eq!(s["reportedCwd"], dir);
}

#[test]
fn session_origin_is_independent_of_connection_state() {
    use bridge_core::{Mailbox, SessionSource};
    let mut m = Mailbox::default();
    m.bind_with_source("one", "reviewer", SessionSource::Mcp)
        .unwrap();
    m.rename("one", "new name").unwrap();
    m.retry("one", 1);
    assert!(m.connected_sessions().is_empty());
    m.retry("one", 0);
    assert_eq!(m.connected_sessions()[0]["source"], "mcp");
    m.disconnect("one");
    assert_eq!(
        serde_json::to_value(&m).unwrap()["sessions"][0]["source"],
        "mcp"
    );
    m.bind_with_source("one", "new name", SessionSource::Mcp)
        .unwrap();
    assert_eq!(m.connected_sessions()[0]["source"], "mcp");
}
