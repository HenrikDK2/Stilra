use super::{Origin, Policy, recordable, saved_records};
use std::os::unix::net::UnixStream;

#[test]
fn panel_control_needs_a_matching_rule_and_is_denied_otherwise() {
    let (stream, _peer) = UnixStream::pair().unwrap();
    let mut policy = Policy::load();
    let origin = Origin::new(&stream, &policy);
    let name = origin.exe.rsplit('/').next().unwrap().to_owned();

    assert!(!policy.panel_allowed(&origin, None));
    policy.panel_control = vec!["other".into()];
    assert!(!policy.panel_allowed(&origin, None));
    policy.panel_control = vec![name];
    assert!(policy.panel_allowed(&origin, None));
}

#[test]
fn only_complete_representable_grants_round_trip() {
    let exe = "/opt/é ditor";
    assert!(recordable(exe));

    for invalid in ["", "relative", "/a\rb", "/a\nb", "/a\0b"] {
        assert!(!recordable(invalid));
    }

    let text = format!("{exe}\n/old\r\n\n/unfinished");
    assert_eq!(saved_records(&text).collect::<Vec<_>>(), [exe]);
}

#[test]
fn remember_never_suppresses_existing_and_new_direct_grants_on_reload() {
    use super::{Direct, Verdict};
    use wm_core::config::{App, Remember, Screenshare, ShareSettings};

    let sandbox = stilra_test::Sandbox::new("share-direct-never");
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let (stream, _peer) = UnixStream::pair().unwrap();
    let origin = Origin::new(&stream, &state.policy);
    let path = sandbox.join("share-direct");
    state.policy.file = Some(path.clone());
    state.policy.saved.clear();
    state.policy.save(&origin.exe);
    let initial = std::fs::read(&path).unwrap();
    let mut share = Screenshare {
        direct: Some(Direct::Ask),
        settings: ShareSettings {
            remember: Remember::Never,
            ..ShareSettings::default()
        },
        ..Screenshare::default()
    };
    state.apply_apps(Vec::new(), share.clone());
    assert!(matches!(state.policy.verdict(Some(&origin)), Verdict::Ask));
    state.policy.save("/other/client");
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    assert_eq!(state.policy.saved.len(), 1);
    let mut app = App::default();
    app.pattern = origin.exe.rsplit('/').next().unwrap().to_owned();
    app.share_direct = Some(Direct::Deny);
    state.apply_apps(vec![app], share.clone());
    assert!(matches!(state.policy.verdict(Some(&origin)), Verdict::Deny));
    share.settings.remember = Remember::Ask;
    state.apply_apps(Vec::new(), share.clone());
    assert!(matches!(
        state.policy.verdict(Some(&origin)),
        Verdict::Allow
    ));
    share.settings.remember = Remember::Never;
    state.apply_apps(Vec::new(), share);
    assert!(matches!(state.policy.verdict(Some(&origin)), Verdict::Ask));
}
