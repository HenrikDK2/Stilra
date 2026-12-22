use super::{Grant, Origin, Policy, recordable, saved_records};
use std::os::unix::net::UnixStream;

#[stilra_unit::test]
fn panel_control_needs_a_matching_rule_and_is_denied_otherwise() {
    let (stream, _peer) = UnixStream::pair().unwrap();
    let mut policy = Policy::load();
    let origin = Origin::new(&stream, &policy);
    assert!(!policy.panel_allowed(&origin, None));
    policy.panel_control = vec!["other".into()];
    assert!(!policy.panel_allowed(&origin, None));
    let config = wm_core::config::Config::parse(
        &format!("app {} {{\n panel-control = allow\n}}\n", origin.exe),
        wm_core::keymap::Mods::SUPER,
    )
    .unwrap();
    policy.configure(&wm_core::config::Screenshare::default(), &config.apps);
    assert!(policy.panel_allowed(&origin, None));
}

#[stilra_unit::test]
fn only_complete_representable_grants_round_trip() {
    let exe = "/opt/é ditor";
    assert!(recordable(exe));

    for invalid in ["", "relative", "/a\rb", "/a\nb", "/a\0b"] {
        assert!(!recordable(invalid));
    }

    let record = format!("v2\t1\t2\t3\t4\t{exe}");
    let text = format!("{exe}\n{record}\n/old\r\n\n{record}");
    assert_eq!(
        saved_records(&text)
            .map(|image| image.record())
            .collect::<Vec<_>>(),
        [record]
    );
}

#[stilra_unit::test]
fn remember_never_suppresses_existing_and_new_direct_grants_on_reload() {
    use super::{Direct, Verdict};
    use wm_core::config::{App, Remember, Screenshare, ShareSettings};

    let sandbox = stilra_test::Sandbox::new("share-direct-never");
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    let (stream, _peer) = UnixStream::pair().unwrap();
    let origin = Origin::new(&stream, &state.consent.policy);
    let path = sandbox.join("share-direct");
    state.consent.policy.file = Some(path.clone());
    state.consent.policy.saved.clear();
    state.consent.policy.save(&origin);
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
    assert!(matches!(
        state.consent.policy.verdict(Some(&origin), Grant::Capture),
        Verdict::Ask
    ));
    state.consent.policy.saved.clear();
    state.consent.policy.save(&origin);
    assert!(state.consent.policy.saved.is_empty());
    state.consent.policy.saved = saved_records(std::str::from_utf8(&initial).unwrap()).collect();
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    assert_eq!(state.consent.policy.saved.len(), 1);
    let mut app = App::default();
    app.pattern = origin.exe.rsplit('/').next().unwrap().to_owned();
    app.share_direct = Some(Direct::Deny);
    state.apply_apps(vec![app], share.clone());
    assert!(matches!(
        state.consent.policy.verdict(Some(&origin), Grant::Capture),
        Verdict::Deny
    ));
    share.settings.remember = Remember::Ask;
    state.apply_apps(Vec::new(), share.clone());
    assert!(matches!(
        state.consent.policy.verdict(Some(&origin), Grant::Capture),
        Verdict::Allow
    ));
    share.settings.remember = Remember::Never;
    state.apply_apps(Vec::new(), share);
    assert!(matches!(
        state.consent.policy.verdict(Some(&origin), Grant::Capture),
        Verdict::Ask
    ));
}

#[stilra_unit::test]
fn isolated_capture_peer() {
    use std::{
        io::Read,
        os::{fd::OwnedFd, unix::process::CommandExt},
        process::Command,
    };
    if let Some(path) = std::env::var_os("ISOLATED_CAPTURE_PEER") {
        let mut peer = UnixStream::connect(path).unwrap();
        let mut byte = [0];
        if peer.read(&mut byte).unwrap() == 1 && byte == [1] {
            let input = OwnedFd::from(peer.try_clone().unwrap());
            let error = Command::new("sh")
                .args(["-c", "printf R; read -r line"])
                .stdin(input)
                .stdout(OwnedFd::from(peer))
                .exec();
            panic!("exec failed: {error}");
        }
    }
}

#[stilra_unit::test]
fn capture_and_panel_grants_do_not_follow_basenames_or_replacements() {
    use super::{Direct, Verdict};
    use std::{
        fs,
        io::{Read, Write},
        os::unix::net::UnixListener,
        process::Command,
    };
    use stilra_test::{HANG_TIMEOUT, KillOnDrop, Sandbox, Watchdog};
    use wm_core::config::{App, Screenshare};

    let _watchdog = Watchdog::start("capture peer", HANG_TIMEOUT);
    let sandbox = Sandbox::new("capture-peer");
    let listener = UnixListener::bind(sandbox.join("socket")).unwrap();
    let executable = std::env::current_exe().unwrap();
    let name = executable.file_name().unwrap();
    let path = sandbox.join(name);
    fs::copy(&executable, &path).unwrap();
    let mut policy = Policy::load();
    policy.file = Some(sandbox.join("grants"));
    policy.saved.clear();
    let connect = |policy: &Policy| {
        let child = KillOnDrop::spawn(
            Command::new(&path)
                .arg("isolated_capture_peer")
                .env("ISOLATED_CAPTURE_PEER", sandbox.join("socket")),
        )
        .unwrap();
        let (socket, _) = listener.accept().unwrap();
        let origin = Origin::new(&socket, policy);
        assert_eq!(origin.pid, Some(child.id()));
        (child, socket, origin)
    };
    let (_first, _socket, first) = connect(&policy);
    let mut rule = App::default();
    rule.pattern = name.to_str().unwrap().into();
    rule.panel_control = Some(true);
    rule.share_direct = Some(Direct::Allow);
    policy.configure(&Screenshare::default(), std::slice::from_ref(&rule));
    assert!(matches!(
        policy.verdict(Some(&first), Grant::Capture),
        Verdict::Ask
    ));
    assert!(!policy.panel_allowed(&first, None));

    rule.pattern = path.to_str().unwrap().into();
    policy.configure(&Screenshare::default(), std::slice::from_ref(&rule));
    assert!(matches!(
        policy.verdict(Some(&first), Grant::Capture),
        Verdict::Allow
    ));
    assert!(policy.panel_allowed(&first, None));
    policy.save(&first);
    policy.saved = saved_records(&fs::read_to_string(sandbox.join("grants")).unwrap()).collect();
    assert_eq!(policy.saved.len(), 1);

    let (_changed, mut peer, changed) = connect(&policy);
    assert!(policy.panel_allowed(&changed, None));
    changed.allow_for_connection(Grant::Capture);
    peer.write_all(&[1]).unwrap();
    let mut ready = [0];
    peer.read_exact(&mut ready).unwrap();
    assert_eq!(&ready, b"R");
    assert!(changed.changed_image());
    assert!(!policy.panel_allowed(&changed, None));
    assert!(matches!(
        policy.verdict(Some(&changed), Grant::Capture),
        Verdict::Ask
    ));

    let replacement = sandbox.join("replacement");
    fs::copy(&executable, &replacement).unwrap();
    fs::rename(replacement, &path).unwrap();
    let (_second, _socket, second) = connect(&policy);
    policy.configure(&Screenshare::default(), std::slice::from_ref(&rule));
    for origin in [&first, &second] {
        assert!(matches!(
            policy.verdict(Some(origin), Grant::Capture),
            Verdict::Ask
        ));
        assert!(!policy.panel_allowed(origin, None));
    }
    policy.configure(&Screenshare::default(), &[]);
    assert!(matches!(
        policy.verdict(Some(&second), Grant::Capture),
        Verdict::Ask
    ));
}

#[stilra_unit::test]
fn explicit_denials_override_grants_even_through_a_symlink() {
    use wm_core::{
        config::{Config, Direct, Screenshare},
        keymap::Mods,
    };
    let sandbox = stilra_test::Sandbox::new("aliased-policy");
    let (stream, _peer) = UnixStream::pair().unwrap();
    let mut policy = Policy::load();
    let origin = Origin::new(&stream, &policy);
    let alias = sandbox.join("current");
    std::os::unix::fs::symlink(&origin.exe, &alias).unwrap();
    let allow = format!(
        "app {} {{\n panel-control = allow\n share-direct = allow\n}}\n",
        origin.exe
    );
    let share = Screenshare {
        direct: Some(Direct::Allow),
        ..Screenshare::default()
    };
    let configure = |policy: &mut Policy, rules: &str| {
        let config = Config::parse(rules, Mods::SUPER).unwrap();
        policy.configure(&share, &config.apps);
    };
    configure(&mut policy, &allow);
    assert!(policy.panel_allowed(&origin, None));
    for (mode, expected) in [("deny", Direct::Deny), ("ask", Direct::Ask)] {
        let restrict = format!(
            "app {} {{\n panel-control = deny\n share-direct = {mode}\n}}\n",
            alias.display()
        );
        configure(&mut policy, &restrict);
        assert!(policy.mode(&origin) == expected);
        for rules in [format!("{allow}{restrict}"), format!("{restrict}{allow}")] {
            configure(&mut policy, &rules);
            assert!(!policy.panel_allowed(&origin, None));
            assert!(policy.mode(&origin) == expected);
        }
    }
}

#[stilra_unit::test]
fn notifications_role_needs_the_launched_pid_and_grants_no_panel_control() {
    let (stream, _peer) = UnixStream::pair().unwrap();
    let policy = Policy::load();
    let mut origin = Origin::new(&stream, &policy);
    let pid = origin.pid;
    origin.identify_notifications(None);
    assert!(!origin.is_notifications(pid));
    origin.identify_notifications(Some(pid.unwrap().wrapping_add(1)));
    assert!(!origin.is_notifications(pid));
    origin.identify_notifications(pid);
    assert!(origin.is_notifications(pid));
    assert!(!origin.is_notifications(None));
    assert!(!policy.panel_allowed(&origin, pid));
}
