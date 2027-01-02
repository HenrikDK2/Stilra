use wm::testing::internals::backend::kms::resume::on_any_mode;
use wm_kms::plan::{ModeUnavailable, Options};

#[stilra_unit::test]
fn a_monitor_without_the_asked_mode_comes_up_in_its_own() {
    let mut options = Options::default();
    options.mode = Some("3840x2160@60".into());
    let mut tried = Vec::new();
    let found = on_any_mode(&mut options, |options| {
        tried.push(options.mode.clone());
        options
            .mode
            .is_none()
            .then_some(7)
            .ok_or(ModeUnavailable.into())
    });
    assert_eq!(found.unwrap(), 7);
    assert_eq!(tried, [Some("3840x2160@60".into()), None]);
    assert!(options.mode.is_some(), "the next monitor may have it");

    // Any other refusal waits for the next look.
    let mut calls = 0;
    let missing = on_any_mode(&mut options, |_| -> wm_kms::plan::Result<()> {
        calls += 1;
        Err("no matching connected output".into())
    });
    assert!(missing.is_err());
    assert_eq!(calls, 1);
}
