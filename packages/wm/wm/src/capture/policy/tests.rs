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
