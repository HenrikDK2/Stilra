//! Workspaces on several monitors of different scale: numbered and free, with a monitor
//! that goes and returns, and `stilra output`.

use stilra_journey::{
    BUTTON_LEFT, Control, Journey, KEY_LEFTMETA, Meta, Options, frame, monitors_in,
};

const MONITORS_NUMBERED: Meta = Meta {
    name: "monitors_numbered",
    risk: "Mod+N does not reach monitor N, a window sent to another monitor's workspace is \
           lost or shown elsewhere, or unplugging and returning mixes up the workspaces",
    doc: "docs/usage/monitors.md#workspaces",
    paths: &[
        "packages/stilra-wm/desktop-model/src",
        "packages/stilra-wm/main/src/output",
        "packages/stilra-wm/dispatch-base/src/output_cycle",
        "packages/stilra-wm/output/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/dispatch-base/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/window-ops/src",
    ],
    ..Meta::DEFAULT
};

const MONITORS_FREE: Meta = Meta {
    name: "monitors_free",
    risk: "a returning monitor shows another workspace than before, takes one that is in use, \
           or changes a scale, a position or the size of a window on the others",
    doc: "docs/usage/monitors.md#unplug-and-return",
    ..MONITORS_NUMBERED
};

const MONITORS_COMMAND: Meta = Meta {
    name: "monitors_command",
    risk: "`stilra output` changes another monitor, leaves the desktop without one, or its \
           setting does not last until the config changes",
    doc: "docs/usage/monitors.md#commands",
    ..MONITORS_NUMBERED
};

const MONITORS_IN_USE: Meta = Meta {
    name: "monitors_in_use",
    risk: "unplugging a monitor with a fullscreen window, a window being dragged or the \
           workspace overview on it loses the window, leaves the overview or the drag behind, \
           or gives the window another size when the monitor returns",
    doc: "docs/usage/monitors.md#unplug-and-return",
    ..MONITORS_NUMBERED
};

const MONITORS_APP_RULE: Meta = Meta {
    name: "monitors_app_rule",
    risk: "an app rule opens a window on another monitor than the one its workspace belongs to, \
           or loses the window while that monitor is unplugged",
    ..MONITORS_NUMBERED
};

const SIZE: (i32, i32) = (800, 600);
const SCALES: &str = "output WM-2 {\n scale = 1.5\n}\noutput WM-3 {\n scale = 2\n}\n";
/// The same with WM-2 unplugged.
const WITHOUT_SECOND: &str =
    "output WM-2 {\n scale = 1.5\n enabled = no\n}\noutput WM-3 {\n scale = 2\n}\n";
const NUMBERED: &str = "output {\n workspaces = numbered\n}\n";

fn options(outputs: usize, config: String) -> Options {
    Options {
        size: SIZE,
        outputs,
        config,
        ..Options::default()
    }
}

fn shown(journey: &mut Journey) -> Vec<String> {
    monitors_in(&journey.ctl("output status").expect("output status"))
}

/// Index from the left of the monitor-wide column of the canvas the window is in.
fn column(journey: &mut Journey, app_id: &str) -> i32 {
    journey.until_mapped(app_id);
    journey.content(app_id)[0] / SIZE.0
}

fn window(journey: &mut Journey, app_id: &str) {
    let client = journey.add_client();
    journey.client(client).create_window(app_id, 0x30_40_50);
    journey.until_mapped(app_id);
}

fn configure(journey: &mut Journey, text: &str) {
    assert_eq!(journey.configure(text), Vec::<String>::new());
}

#[test]
fn monitors_numbered() {
    let config = format!("{NUMBERED}{SCALES}");
    stilra_journey::run(&MONITORS_NUMBERED, options(3, config.clone()), |journey| {
        assert_eq!(shown(journey), ["WM-1#1=1", "WM-2#2=2", "WM-3#3=3"]);
        window(journey, "first");
        journey.key("Super+3");
        window(journey, "third");
        assert_eq!(column(journey, "third"), 2, "Mod+3 focused monitor 3");
        journey.key("Super+Shift+2");
        journey.until("the window to reach monitor 2", |j| {
            j.content("third")[0] / SIZE.0 == 1
        });
        journey.key("Super+1");
        journey.key("Super+7");
        assert_eq!(shown(journey), ["WM-1#1=7", "WM-2#2=2", "WM-3#3=3"]);

        configure(journey, &format!("{NUMBERED}{WITHOUT_SECOND}"));
        assert_eq!(shown(journey), ["WM-1#1=7", "WM-3#3=3"], "numbers stay");
        journey.key("Super+2");
        assert_eq!(shown(journey), ["WM-1#1=2", "WM-3#3=3"], "still reachable");
        assert_eq!(column(journey, "third"), 0);

        configure(journey, &config);
        assert_eq!(shown(journey), ["WM-1#1=7", "WM-2#2=2", "WM-3#3=3"]);
        assert_eq!(column(journey, "third"), 1, "back on monitor 2");
        journey.key("Super+1");
        assert_eq!(column(journey, "first"), 0);

        configure(journey, SCALES);
        journey.key("Super+3");
        journey.key("Super+8");
        assert_eq!(shown(journey), ["WM-1#1=1", "WM-2#2=2", "WM-3#3=8"], "free");
        configure(
            journey,
            "output WM-2 {\n workspaces = 8 9\n primary = yes\n}\n",
        );
        assert_eq!(shown(journey), ["WM-2#1=2", "WM-1#2=1", "WM-3#3=3"]);
        journey.key("Super+9");
        assert_eq!(shown(journey), ["WM-2#1=9", "WM-1#2=1", "WM-3#3=3"]);
    });
}

#[test]
fn monitors_free() {
    stilra_journey::run(&MONITORS_FREE, options(3, SCALES.into()), |journey| {
        window(journey, "first");
        journey.key("Super+2");
        journey.key("Super+5");
        window(journey, "second");
        journey.key("Super+3");
        window(journey, "third");
        let before = journey.ctl("output status").expect("status");
        let places = ["first", "second", "third"].map(|app| journey.content(app));
        assert_eq!(shown(journey), ["WM-1#1=1", "WM-2#2=5", "WM-3#3=3"]);

        // Two monitors drop off one after the other and return in another order.
        configure(journey, WITHOUT_SECOND);
        let third_only = "output WM-1 {\n enabled = no\n}\n";
        configure(journey, &format!("{third_only}{WITHOUT_SECOND}"));
        assert_eq!(shown(journey), ["WM-3#3=3"]);
        configure(journey, &format!("{third_only}{SCALES}"));
        configure(journey, SCALES);
        journey.until("every window to be back in place", |j| {
            ["first", "second", "third"].map(|app| j.content(app)) == places
        });
        assert_eq!(journey.ctl("output status").expect("status"), before);

        // Another monitor took its workspace meanwhile.
        configure(journey, WITHOUT_SECOND);
        journey.key("Super+5");
        configure(journey, SCALES);
        assert_eq!(shown(journey), ["WM-1#1=1", "WM-2#2=2", "WM-3#3=5"]);
        assert_eq!(column(journey, "second"), 2);
    });
}

fn unplug_second(journey: &mut Journey) {
    configure(journey, WITHOUT_SECOND);
    journey.frames(5);
    assert_eq!(shown(journey), ["WM-1#1=1", "WM-3#3=3"]);
}

fn plug_second_in(journey: &mut Journey) {
    configure(journey, SCALES);
    journey.frames(5);
    assert_eq!(shown(journey), ["WM-1#1=1", "WM-2#2=2", "WM-3#3=3"]);
}

#[test]
fn monitors_in_use() {
    stilra_journey::run(&MONITORS_IN_USE, options(3, SCALES.into()), |journey| {
        window(journey, "first");
        journey.key("Super+2");
        window(journey, "second");
        let tile = journey.content("second");

        journey.step("a fullscreen window");
        journey.key("Super+f");
        let whole = [SIZE.0, 0, SIZE.0, SIZE.1];
        journey.until("the window to fill WM-2", |j| j.content("second") == whole);
        unplug_second(journey);
        journey.key("Super+2");
        journey.until("it to fill the monitor that shows it now", |j| {
            let [x, y, width, height] = j.content("second");
            [x % SIZE.0, y, width, height] == [0, 0, SIZE.0, SIZE.1]
        });
        // It opened on WM-3, which shows its own workspace again.
        journey.key("Super+3");
        plug_second_in(journey);
        journey.until("it to fill WM-2 again", |j| j.content("second") == whole);
        journey.key("Super+2");
        journey.key("Super+f");
        journey.until("its tile", |j| j.content("second") == tile);

        journey.step("a window being dragged");
        journey.send_key(KEY_LEFTMETA, true);
        journey.pointer_to(SIZE.0 + 300, 300);
        journey.button(BUTTON_LEFT, true);
        journey.pointer_to(SIZE.0 + 340, 330);
        journey.frames(2);
        unplug_second(journey);
        journey.pointer_to(200, 200);
        journey.button(BUTTON_LEFT, false);
        journey.send_key(KEY_LEFTMETA, false);
        plug_second_in(journey);
        assert_eq!(column(journey, "second"), 1, "still on its workspace");

        journey.step("the workspace overview");
        journey.key("Super+2");
        let desktop = journey.until_frame("the wallpaper to be back on WM-2", |frame| {
            let [_, second, third] = [0, 1, 2].map(|column| frame.rgb(column * 800 + 730, 460));
            second == third && second != frame.rgb(400, 300)
        });
        journey.send_key(KEY_LEFTMETA, true);
        journey.key("w");
        journey.until_frame("the overview", |frame| *frame != desktop);
        unplug_second(journey);
        journey.send_key(KEY_LEFTMETA, false);
        plug_second_in(journey);
        journey.key("Super+2");
        journey.until_frame("the desktop without the overview", |frame| {
            frame::whole_difference(frame, &desktop) <= 2
        });
    });
}

#[test]
fn monitors_app_rule() {
    let rules = "app early {\n workspace = 2\n}\napp late {\n workspace = 2\n}\n";
    let config = format!("{NUMBERED}{SCALES}{rules}");
    let without_second = format!("{NUMBERED}{WITHOUT_SECOND}{rules}");
    stilra_journey::run(&MONITORS_APP_RULE, options(3, config.clone()), |journey| {
        window(journey, "early");
        assert_eq!(column(journey, "early"), 1);

        configure(journey, &without_second);
        journey.key("Super+1");
        let client = journey.add_client();
        journey.client(client).create_window("late", 0x30_40_50);
        journey.frames(5);
        configure(journey, &config);
        assert_eq!(shown(journey), ["WM-1#1=1", "WM-2#2=2", "WM-3#3=3"]);
        journey.frames(5);
        assert_eq!(column(journey, "late"), 1);
        assert_eq!(column(journey, "early"), 1);
    });
}

#[test]
fn monitors_command() {
    stilra_journey::run(&MONITORS_COMMAND, options(2, SCALES.into()), |journey| {
        let line = |journey: &mut Journey, words: &str| {
            let reply = journey.ctl(&format!("output {words}"));
            journey.advance(std::time::Duration::ZERO);
            reply
        };
        let status = line(journey, "status").expect("status");
        assert_eq!(
            status.lines().collect::<Vec<_>>(),
            [
                "WM-1: \"Stilra Virtual WM-1\" number=1 workspace=1 mode=800x600@120 scale=1 \
                 position=0,0 primary",
                "WM-2: \"Stilra Virtual WM-2\" number=2 workspace=2 mode=800x600@120 scale=1.5 \
                 position=800,0",
            ]
        );
        let changed = line(journey, "position 0,600 Stilra Virtual WM-2").expect("position");
        assert!(changed.ends_with("scale=1.5 position=0,600"), "{changed}");
        let changed = line(journey, "scale 1.25 WM-2").expect("scale");
        assert!(changed.ends_with("scale=1.25 position=0,600"), "{changed}");
        let changed = line(journey, "mode 1024x768@75 WM-2").expect("mode");
        assert!(changed.contains("mode=1024x768@75 "), "{changed}");
        let changed = line(journey, "primary WM-2").expect("primary");
        assert!(
            changed.contains("number=1") && changed.ends_with("primary"),
            "{changed}"
        );

        assert_eq!(
            line(journey, "off WM-1").expect("off"),
            "WM-1: \"Stilra Virtual WM-1\" off"
        );
        let refused = line(journey, "off WM-2").expect_err("the last monitor stays on");
        assert!(refused.contains("only monitor"), "{refused}");

        // The config decides again once its output blocks change.
        configure(
            journey,
            &format!("{SCALES}output WM-1 {{\n vrr = off\n}}\n"),
        );
        assert_eq!(shown(journey), ["WM-2#1=2", "WM-1#2=1"]);
        let status = line(journey, "status WM-2").expect("status");
        assert!(status.contains("scale=1.5 position=800,0"), "{status}");
        let duplicates = "output WM-1 {\n workspaces = 4\n}\noutput WM-2 {\n workspaces = 4\n}\n";
        let problems = journey.configure(duplicates);
        assert!(
            problems[0].contains("Workspace 4 already belongs to WM-1."),
            "{problems:?}"
        );
    });
}

stilra_journey::catalog!(
    MONITORS_NUMBERED,
    MONITORS_FREE,
    MONITORS_IN_USE,
    MONITORS_APP_RULE,
    MONITORS_COMMAND
);
