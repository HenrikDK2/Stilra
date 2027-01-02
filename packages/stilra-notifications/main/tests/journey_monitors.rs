//! Toasts on two monitors: they appear where the user is, stay there, and survive the
//! monitor going away.

use std::time::Duration;
use stilra_journey::{
    Control, Journey, Meta, Options,
    notify::{Desk, Note},
    panel::panel_control,
};

const NOTIFICATION_MONITORS: Meta = Meta {
    name: "notification_monitors",
    risk: "a toast appears on a monitor nobody looks at, follows the focus while it is shown, \
           or is lost when its monitor is unplugged",
    doc: "docs/usage/monitors.md#unplug-and-return",
    paths: &[
        "packages/stilra-notifications",
        "packages/stilra-wm/main/src/handlers/desktop/panel",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/shell-model/src",
        "packages/stilra-wm/proto-base/src",
        "packages/stilra-wm/lifecycle/src",
        "packages/stilra-wm/shell-proto/src",
        "packages/stilra-wm/window-ops/src/panel.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const WIDTH: i32 = 900;
const CONFIG: &str = "notifications {\n timeout-normal = 3000\n}\n";

fn column(journey: &Journey) -> Option<i32> {
    Some(journey.layer("notifications")?.rect?[0] / WIDTH)
}

#[test]
fn notification_monitors() {
    let options = Options {
        size: (WIDTH, 700),
        outputs: 2,
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&NOTIFICATION_MONITORS, options, |journey: &mut Journey| {
        let mut desk = Desk::start();
        desk.daemon(journey, env!("CARGO_BIN_EXE_stilra-notify"), CONFIG);
        journey.key("Super+2");
        desk.notify(journey, Note::new("First", "on the second monitor"));
        journey.until("the toast on the focused monitor", |j| column(j) == Some(1));

        journey.key("Super+1");
        desk.notify(journey, Note::new("Second", "joins the first"));
        journey.frames(20);
        assert_eq!(column(journey), Some(1), "the stack stays together");
        journey.advance(Duration::from_secs(4));
        journey.until("the toasts to expire", |j| column(j).is_none());
        desk.notify(journey, Note::new("Third", "on the first monitor"));
        journey.until("a new stack where the focus is", |j| column(j) == Some(0));

        journey.ctl("output off WM-1").expect("unplugged");
        journey.until("the toast to move to the monitor that is left", |j| {
            column(j) == Some(0) && j.monitors() == ["WM-2#2=2"]
        });
        let layers = journey.layers();
        let toasts = layers.iter().filter(|l| l.namespace == "notifications");
        assert_eq!(toasts.count(), 1);

        // At 3x the default 320 logical pixels no longer fit between the margins.
        let config = format!("{}\noutput {{\n scale = 3\n}}\n", panel_control());
        assert_eq!(journey.configure(&config), Vec::<String>::new());
        journey.until("the same toast to fit the smaller logical width", |j| {
            let Some([x, _, w, _]) = j.layer("notifications").and_then(|l| l.rect) else {
                return false;
            };
            x == 36 && w == WIDTH - 72
        });
    });
}

stilra_journey::catalog!(NOTIFICATION_MONITORS);
