//! What the greeter's compositor tells the log about the frame the handoff
//! copies, with the calls its frames, its end and its handoff make.

use super::rig::{Rig, SECOND};
use crate::render::animation::login::AnimationLoginState as _;
use crate::render::animation::login::report::LoginReportState as _;
use crate::render::animation::session::AnimationSessionState as _;

const MS: u64 = 1_000_000;

/// A sign-in up to the handoff: the greeter disconnects at 2.5 s, the loop wakes
/// at 3 s, and the session ends 45 ms later. Returns the lines that warn, and all
/// lines as text.
fn sign_in(rig: &mut Rig) -> (usize, Vec<String>) {
    rig.wake(SECOND);
    rig.lock();
    rig.show_login_screen();
    rig.wake(2 * SECOND);
    rig.disconnect();
    rig.wake(3 * SECOND);
    let gone = 2 * SECOND + SECOND / 2;
    rig.state.login_session_ends(3 * SECOND + 45 * MS);
    let output = rig.state.outputs[0].id;
    rig.state.login_handoff(output, Some(gone));
    let notes = rig.state.login_notes();
    let warnings = notes.iter().filter(|note| note.warns()).count();

    (
        warnings,
        notes.iter().map(|note| format!("{note:?}")).collect(),
    )
}

#[stilra_unit::test]
fn a_sign_in_tells_of_the_hold_and_the_login_screen_it_copied() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    let (warnings, lines) = sign_in(&mut rig);
    assert_eq!(warnings, 0);
    assert_eq!(
        lines,
        [
            "HoldStarted",
            "HoldEnded { reason: SessionEnded, held_ms: 45 }",
            "Handoff { output: 1, login_screen: true, after_disconnect_ms: Some(-500) }",
        ]
    );
}

#[stilra_unit::test]
fn a_frame_drawn_after_the_login_screen_is_gone_warns_at_the_handoff() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.hold = false;
    let (warnings, lines) = sign_in(&mut rig);
    assert_eq!(warnings, 1);
    assert_eq!(
        lines,
        ["Handoff { output: 1, login_screen: false, after_disconnect_ms: Some(500) }"]
    );
}

#[stilra_unit::test]
fn a_wallpaper_that_maps_before_the_first_frame_is_timed_against_it() {
    let Some(mut rig) = Rig::new(false) else {
        return;
    };
    let output = rig.state.outputs[0].id;
    rig.state.begin_login(&[output]);
    rig.state.reveal_login();
    rig.show_wallpaper();
    std::thread::sleep(std::time::Duration::from_millis(5));
    rig.wake(stilra_sys::time::monotonic_ns());

    let lines = format!("{:?}", rig.state.login_notes());
    assert!(lines.contains("wallpaper: true"), "{lines}");
    assert!(lines.contains("map_after_commit_ms: Some(-"), "{lines}");
}

#[stilra_unit::test]
fn a_hold_that_runs_out_is_told_once() {
    let Some(mut rig) = Rig::new(true) else {
        return;
    };
    rig.wake(SECOND);
    rig.lock();
    rig.show_login_screen();
    rig.wake(2 * SECOND);
    rig.disconnect();

    for now in [3, 4, 6, 7] {
        rig.wake(now * SECOND);
    }

    let lines: Vec<_> = rig.state.login_notes().iter().collect();
    assert_eq!(
        format!("{lines:?}"),
        "[HoldStarted, HoldEnded { reason: TimedOut, held_ms: 3000 }]"
    );
}
