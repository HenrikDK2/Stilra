use super::refused;
use stilra_scale::Transform;
use wm_core::config::NamedOutput;

#[test]
fn a_rotated_monitor_is_shown_upright_with_a_reason() {
    let mut portrait = NamedOutput::new("ACME Tall 7");
    portrait.transform = Some(Transform::Rotate90);
    let mut plain = NamedOutput::new("DP-1");
    plain.transform = Some(Transform::Normal);
    let named = [portrait, plain];

    assert!(refused(&named, "DP-2", "ACME Tall 7").is_some_and(|text| text.starts_with("DP-2: ")));
    assert_eq!(refused(&named, "DP-1", ""), None);
    assert_eq!(refused(&named, "DP-3", ""), None);
}
