use bridge_core::Mailbox;

#[test]
fn cleanup_protects_active_and_unacked() {
    let mut m = Mailbox::default();
    m.bind("s1", "a").unwrap();
    let done = m.submit("a", "done").unwrap();
    let (id2, _) = m.take_next("s1").unwrap();
    assert_eq!(id2, done);
    m.finish(&done, Ok("reply".into())).unwrap(); // Completed, un-ACK'd
    let acked = m.submit("a", "acked").unwrap();
    let (id3, _) = m.take_next("s1").unwrap();
    assert_eq!(id3, acked);
    m.finish(&acked, Ok("r".into())).unwrap();
    m.ack(&acked).unwrap();
    let failed = m.submit("a", "failed").unwrap();
    let (id4, _) = m.take_next("s1").unwrap();
    assert_eq!(id4, failed);
    m.finish(&failed, Err(())).unwrap(); // Failed terminal

    let r = m.submit("a", "running").unwrap();
    assert_eq!(m.take_next("s1").unwrap().0, r);
    let q = m.submit("a", "queued").unwrap();
    m.cleanup(); // nothing is old yet — but ACK'd/Failed may be evicted only under byte pressure; with low volume nothing should go
    assert!(m.get(&q).is_ok());
    assert!(m.get(&r).is_ok());
    assert!(m.get(&done).is_ok()); // un-ACK'd Completed protected
    assert!(m.get(&acked).is_ok());
    assert!(m.get(&failed).is_ok());
}
