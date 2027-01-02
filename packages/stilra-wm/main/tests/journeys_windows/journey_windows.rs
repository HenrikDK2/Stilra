//! Window actions move the window where the action says, and back again.
//!
//! Python's `windows` case drove foot through each action and read its outline from
//! the frame; here the compositor's own layout answers, and the frame confirms what a
//! user sees (fullscreen fills the output).

use stilra_journey::{
    BUTTON_LEFT, BUTTON_RIGHT, Control, Journey, KEY_LEFTMETA, Meta, Options, Pixels, frame,
};

const WINDOWS_SEND: Meta = Meta {
    name: "windows_send",
    risk: "Super+Shift+digit sends the focused window to the wrong workspace, or it does \
           not come back to its tile when the user follows it there",
    doc: "docs/usage/shortcuts.md#keybindings",
    paths: &[
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/core/api/src/keymap.rs",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/backend-loop/src",
    ],
    replaces: "python journey windows.py step 'send the focused foot window through every \
               workspace' (case windows; foot replaced by an in-process test client)",
    ..Meta::DEFAULT
};

const WINDOWS_MOVE_RESIZE: Meta = Meta {
    name: "windows_move_resize",
    risk: "float, Super-drag move, Super-right-drag resize, retile or fullscreen leaves the \
           window in the wrong place: it does not shrink, follow the pointer, grow, return to \
           its tile or fill the output",
    doc: "docs/usage/desktop.md#floating",
    paths: &[
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/main/src/input",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/input-ops/src",
    ],
    replaces: "python journey windows.py step 'float, move, resize, tile and fullscreen foot' \
               (case windows; foot replaced by an in-process test client; cursor shapes and \
               drag latency stay with tier 2)",
    ..Meta::DEFAULT
};

const COLOR: u32 = 0x20_60_c0;

fn open(journey: &mut Journey) -> [i32; 4] {
    let client = journey.add_client();
    journey.client(client).create_window("journey-a", COLOR);
    journey.until("journey-a to tile", |journey| {
        journey
            .windows()
            .first()
            .is_some_and(|window| window.rect.is_some())
    });

    journey.window("journey-a").rect.expect("laid out")
}

#[test]
fn windows_send() {
    stilra_journey::run(
        &WINDOWS_SEND,
        Options::default(),
        |journey: &mut Journey| {
            let tiled = open(journey);

            for digit in "2345678901".chars() {
                let target = (digit.to_digit(10).expect("digit") as usize + 9) % 10;
                let from = journey.workspace();
                journey.key(&format!("Super+Shift+{digit}"));
                journey.frames(1);
                let sent = journey.window("journey-a");
                assert_eq!(
                    journey.workspace(),
                    from,
                    "sending stays on workspace {from}"
                );
                assert_eq!(sent.workspace, Some(target), "Super+Shift+{digit} target");
                assert!(sent.rect.is_none(), "the sent window left workspace {from}");

                journey.key(&format!("Super+{digit}"));
                journey.frames(1);
                assert_eq!(journey.workspace(), target, "Super+{digit} followed");
                assert_eq!(
                    journey.window("journey-a").rect,
                    Some(tiled),
                    "workspace {target} shows the sent window in its tile"
                );
            }
        },
    );
}

/// Holds Super and drags `button` from `from` through `path`, one frame per step.
fn drag(journey: &mut Journey, button: u32, from: (i32, i32), path: &[(i32, i32)]) {
    journey.send_key(KEY_LEFTMETA, true);
    journey.pointer_to(from.0, from.1);
    journey.button(button, true);

    for &step in path {
        journey.pointer_to(step.0, step.1);
        journey.frames(1);
    }

    journey.button(button, false);
    journey.send_key(KEY_LEFTMETA, false);
    journey.frames(1);
}

fn rect(journey: &Journey) -> [i32; 4] {
    journey.window("journey-a").rect.expect("laid out")
}

#[test]
fn windows_move_resize() {
    stilra_journey::run(&WINDOWS_MOVE_RESIZE, Options::default(), |journey| {
        let tiled = open(journey);

        journey.key("Super+t");
        journey.frames(1);
        let floating = rect(journey);
        assert!(journey.window("journey-a").floating, "Super+t floats");
        assert!(
            floating[2] < tiled[2],
            "float shrinks {tiled:?} to {floating:?}"
        );

        let [left, top, width, height] = floating;
        let center = (left + width / 2, top + height / 2);
        drag(
            journey,
            BUTTON_LEFT,
            center,
            &[(center.0 + 80, center.1), (center.0 + 160, center.1)],
        );
        let moved = rect(journey);
        assert_eq!(
            [moved[0], moved[1], moved[2], moved[3]],
            [left + 160, top, width, height],
            "Super-drag moved the window with the pointer"
        );

        let corner = (moved[0] + moved[2] - 20, moved[1] + moved[3] - 20);
        drag(
            journey,
            BUTTON_RIGHT,
            corner,
            &[(corner.0 + 90, corner.1 + 45)],
        );
        let resized = rect(journey);
        assert!(
            resized[2] >= width + 50 && resized[3] >= height + 25,
            "Super-right-drag grew {moved:?} to {resized:?}"
        );

        journey.key("Super+t");
        journey.until("the window to retile", |j| j.animation().settled);
        assert_eq!(rect(journey), tiled, "Super+t retiles to the old tile");

        journey.key("Super+f");
        journey.until("fullscreen to settle", |j| j.animation().settled);
        let shot = journey.frame();
        let output = [0, 0, shot.width as i32, shot.height as i32];
        assert_eq!(rect(journey), output, "fullscreen fills the output");
        assert!(
            shot.uniform(output, frame::rgb(COLOR), 2),
            "fullscreen shows only the window: no border, panel or wallpaper"
        );

        journey.key("Super+f");
        journey.until("leaving fullscreen to settle", |j| j.animation().settled);
        assert_eq!(rect(journey), tiled, "leaving fullscreen restores the tile");
    });
}

stilra_journey::catalog!(WINDOWS_SEND, WINDOWS_MOVE_RESIZE);
