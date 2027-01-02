use std::os::unix::net::UnixStream;
use wm::internals::config::ConfigState as _;
use wm_capture_ops::policy::{Grant, Origin, Verdict};
use wm_core::config::{App, Direct, Screenshare};

#[stilra_unit::test]
fn a_reload_applies_the_direct_capture_rules() {
    let (harness, _client) = stilra_journey::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let (stream, _peer) = UnixStream::pair().unwrap();
    let origin = Origin::new(&stream, &state.consent.policy);
    let share = Screenshare {
        direct: Some(Direct::Ask),
        ..Screenshare::default()
    };
    let mut app = App::default();
    app.pattern = origin.exe.rsplit('/').next().unwrap().to_owned();
    app.share_direct = Some(Direct::Deny);

    state.apply_apps(vec![app], share.clone());
    assert!(matches!(
        state.consent.policy.verdict(Some(&origin), Grant::Capture),
        Verdict::Deny
    ));
    state.apply_apps(Vec::new(), share);
    assert!(matches!(
        state.consent.policy.verdict(Some(&origin), Grant::Capture),
        Verdict::Ask
    ));
}
