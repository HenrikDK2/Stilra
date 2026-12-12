//! Keyboard navigation of the Super+W overview. The overview's selection is the active
//! workspace (selecting switches to it), so `workspace()` reads the selection; the
//! frame shows whether the overview covers the desktop.

use stilra_journey::{Clock, Control, Frame, Input, Journey, KEY_LEFTMETA, Meta, Options, frame};

const WINDOWS_OVERVIEW_CYCLE: Meta = Meta {
    name: "windows_overview_cycle",
    risk: "Super+W does not select the next occupied workspace, Tab does not wrap to the \
           first one, Escape does not restore the origin workspace and a sharp desktop, \
           or releasing Super does not switch to the selection",
    doc: "docs/behavior/behavior-input.md#keybindings",
    paths: &[
        "packages/wm/wm/src/render/overview",
        "packages/wm/wm/src/state",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_overview.py steps 'wrap from workspace 7 to 1, then \
               cancel to workspace 2' and the release that picks the selection (case \
               windows; foot and GTK replaced by in-process test clients)",
};

const WINDOWS_OVERVIEW_CHANGING: Meta = Meta {
    name: "windows_overview_changing",
    risk: "the overview does not skip empty workspaces to one a window was sent to, or \
           closing and reopening the selected workspace's only window while the overview \
           is open loses the selection or the focus on release",
    doc: "docs/behavior/behavior-input.md#keybindings",
    paths: &[
        "packages/wm/wm/src/render/overview",
        "packages/wm/wm/src/state",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey window_overview.py changing_workspaces (case windows; the \
               card pixels replaced by the selection, the GTK window by a test client)",
};

const KEY_ESC: u32 = 1;
const KEY_TAB: u32 = 15;
const KEY_W: u32 = 17;

fn tap(journey: &mut Journey, code: u32) {
    for down in [true, false] {
        journey.input(Input::Key { code, down });
    }

    journey.frames(1);
}

fn open_overview(journey: &mut Journey) {
    journey.send_key(KEY_LEFTMETA, true);
    tap(journey, KEY_W);
}

fn release_super(journey: &mut Journey) {
    journey.send_key(KEY_LEFTMETA, false);
    journey.frames(2);
}

fn differs(first: &Frame, second: &Frame) -> u8 {
    let full = [0, 0, first.width as i32, first.height as i32];

    frame::max_difference(first, second, full)
}

/// Opens a window on 1-based workspace `number`.
fn window_on(journey: &mut Journey, number: usize, color: u32) -> wm::testing::ClientId {
    journey.key(&format!("Super+{}", number % 10));
    let client = journey.add_client();
    let app_id = format!("on-{number}");
    journey.client(client).create_window(&app_id, color);
    journey.until(&format!("{app_id} to map"), |j| {
        j.windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some(app_id.as_str()) && w.rect.is_some())
    });

    client
}

fn settled_frame(journey: &mut Journey) -> Frame {
    journey.frames(2);

    journey.frame()
}

#[test]
fn windows_overview_cycle() {
    stilra_journey::run(&WINDOWS_OVERVIEW_CYCLE, Options::default(), |journey| {
        for (number, color) in [(1, 0x30_60_90), (7, 0xa0_40_20), (2, 0x20_80_40)] {
            window_on(journey, number, color);
        }

        let sharp = settled_frame(journey);
        assert_eq!(journey.workspace(), 1, "on workspace 2");

        open_overview(journey);
        assert_eq!(
            journey.workspace(),
            6,
            "Super+W selects the next occupied, 7"
        );
        let overview = settled_frame(journey);
        assert!(
            differs(&sharp, &overview) > 16,
            "the overview covers the desktop"
        );
        tap(journey, KEY_TAB);
        assert_eq!(journey.workspace(), 0, "Tab wraps from 7 to 1");
        tap(journey, KEY_TAB);
        assert_eq!(journey.workspace(), 1, "Tab moves on to 2");
        tap(journey, KEY_TAB);
        tap(journey, KEY_ESC);
        assert_eq!(journey.workspace(), 1, "Escape restores the origin, 2");
        let cancelled = settled_frame(journey);
        assert!(
            differs(&sharp, &cancelled) <= 2,
            "Escape leaves a sharp desktop"
        );
        release_super(journey);
        assert_eq!(
            journey.workspace(),
            1,
            "Super released after Escape stays on 2"
        );

        open_overview(journey);
        release_super(journey);
        assert_eq!(
            journey.workspace(),
            6,
            "releasing Super switches to the selection"
        );
        let picked = settled_frame(journey);
        tap(journey, KEY_ESC);
        assert!(
            differs(&picked, &settled_frame(journey)) <= 2,
            "the overview closed"
        );
    });
}

#[test]
fn windows_overview_changing() {
    stilra_journey::run(&WINDOWS_OVERVIEW_CHANGING, Options::default(), |journey| {
        window_on(journey, 2, 0x20_80_40);
        journey.key("Super+7");
        let moved = stilra_journey::compositor::Painter::open(journey, "on-7", 3);
        journey.key("Super+Shift+0");
        journey.frames(1);
        let window = journey.window("on-7");
        assert_eq!(
            window.workspace,
            Some(9),
            "Super+Shift+0 sends it to workspace 10"
        );
        journey.key("Super+2");

        open_overview(journey);
        assert_eq!(journey.workspace(), 9, "the overview skips from 2 to 10");

        // The selected workspace's only window closes, then a new one opens there.
        drop(moved);
        journey.until("the window to close", |j| {
            j.windows()
                .iter()
                .all(|w| w.app_id.as_deref() != Some("on-7"))
        });
        assert_eq!(journey.workspace(), 9, "the selection stays on 10");
        let client = journey.add_client();
        journey.client(client).create_window("again", 0x60_20_80);
        journey.until("the new window to map", |j| {
            j.window("again").rect.is_some()
        });
        release_super(journey);
        assert_eq!(journey.workspace(), 9, "release keeps workspace 10");
        let again = journey.window("again");
        assert_eq!(again.workspace, Some(9), "the new window opened on 10");
        assert_eq!(journey.focused(), Some(again.id), "release focuses it");
    });
}

const WINDOWS_OVERVIEW_DRAG: Meta = Meta {
    name: "windows_overview_drag",
    risk: "dragging a window ignores a custom Shift+Tab destination or opens the overview \
           even when the shortcut is disabled",
    doc: "docs/behavior/behavior-intro.md#behavior",
    paths: &[
        "packages/wm/wm/src/render/overview",
        "packages/wm/wm-core/src/config",
        "packages/wm/wm/src/drag.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

#[test]
fn windows_overview_drag() {
    use stilra_journey::BUTTON_LEFT;

    const KEY_LEFTSHIFT: u32 = 42;
    let options = Options {
        config: "keybinds {\n Mod+Shift+Tab = workspace 4\n Shift+Tab = none\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_OVERVIEW_DRAG, options, |journey| {
        window_on(journey, 1, 0x30_60_90);
        journey.send_key(KEY_LEFTMETA, true);
        journey.input(Input::PointerTo { x: 500., y: 380. });
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: true,
        });
        journey.input(Input::PointerTo { x: 530., y: 410. });
        journey.send_key(KEY_LEFTSHIFT, true);
        tap(journey, KEY_TAB);
        assert_eq!(journey.workspace(), 3, "the configured destination");
        assert_eq!(journey.window("on-1").workspace, Some(3));

        journey.send_key(KEY_LEFTMETA, false);
        tap(journey, KEY_TAB);
        assert_eq!(journey.workspace(), 3, "plain Shift+Tab disabled");
        journey.send_key(KEY_LEFTSHIFT, false);
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: false,
        });
        journey.frames(1);
        assert_eq!(journey.window("on-1").workspace, Some(3));
    });
}

stilra_journey::catalog!(
    WINDOWS_OVERVIEW_CYCLE,
    WINDOWS_OVERVIEW_CHANGING,
    WINDOWS_OVERVIEW_DRAG
);
