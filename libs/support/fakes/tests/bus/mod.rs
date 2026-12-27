use stilra_dbus::testing::TestBus;

fn require<T>(start: impl FnOnce() -> Option<T>, missing: impl FnOnce()) -> Option<T> {
    start().or_else(|| {
        missing();
        None
    })
}

pub fn start() -> Option<TestBus> {
    require(TestBus::start, || {
        assert!(!stilra_test::needs(
            std::thread::current().name().unwrap_or("scripted peer"),
            "dbus-daemon",
            Err("not installed".into())
        ));
    })
}

#[test]
fn only_absence_records_a_skip() {
    let mut skipped = false;
    assert_eq!(require(|| None::<()>, || skipped = true), None);
    assert!(skipped);
    assert_eq!(require(|| Some(1), || panic!("unexpected skip")), Some(1));
    let failure = std::panic::catch_unwind(|| require::<()>(|| panic!("broken setup"), || {}));
    assert!(failure.is_err());
}
