use super::*;

#[test]
fn game_input_correlates_queue_by_opaque_press() {
    let stamps = Stamps {
        presses: vec![10; WARMUP + 1],
        receipts: vec![15; WARMUP + 1],
        commits: vec![16; WARMUP + 1],
        ..Stamps::default()
    };
    let mut trace = [
        (11, "key_in", "5000000001:1"),
        (12, "keyboard-queued", "5000000001"),
        (13, "key_in", "5000000002:0"),
        (14, "keyboard-flush", "1"),
        (17, "kms-ready", "1"),
        (18, "kms-latch", "1"),
    ]
    .map(|(stamp, name, arg)| TraceEvent {
        stamp,
        name: name.into(),
        arg: arg.into(),
    });
    let measured = stages(&trace, &stamps, &[19], 20).unwrap();
    assert_eq!(measured[1], ("dispatch", vec![11]));
    assert_eq!(measured[2], ("queued", vec![12]));
    trace[1].arg = "5000000002".into();
    assert!(stages(&trace, &stamps, &[19], 20).is_err());
}
