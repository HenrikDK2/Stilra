//! Seek on two monitors of different size and scale: it opens where the user is and closes
//! with its monitor.

use stilra_journey::{Journey, Meta, Options};

const SEEK_MONITORS: Meta = Meta {
    name: "seek_monitors",
    risk: "Seek opens on another monitor than the focused one, uses the wrong scale there, or \
           moves to a remaining monitor or hangs when its monitor is unplugged",
    doc: "docs/usage/monitors.md#unplug-and-return",
    paths: &[
        "packages/stilra-launcher/main",
        "packages/stilra-wm/input-base/src/window_management/layers.rs",
        "packages/stilra-wm/input-base/src/window_management/layers.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const NAMESPACE: &str = "stilra-seek";
const WIDTH: i32 = 1280;

#[test]
fn seek_monitors() {
    let options = Options {
        size: (WIDTH, 800),
        outputs: 2,
        config: "output WM-2 {\n scale = 1.5\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&SEEK_MONITORS, options, |journey: &mut Journey| {
        journey.key("Super+2");
        let seek = journey.launch(env!("CARGO_BIN_EXE_stilra-seek"), &[]);
        journey.until("Seek on the focused monitor", |j| {
            j.layer(NAMESPACE)
                .and_then(|layer| layer.rect)
                .is_some_and(|[x, y, width, _]| {
                    // A quarter down, its 560 logical pixels at scale 1.5.
                    x >= WIDTH && y == 200 && width == 840
                })
        });

        journey.ctl("output off WM-2").expect("unplugged");
        journey.until("Seek to close with its monitor", |j| {
            j.layer(NAMESPACE).is_none()
        });
        assert!(journey.until_exit(seek), "Seek ends cleanly");
        assert_eq!(journey.monitors(), ["WM-1#1=1"]);
    });
}

stilra_journey::catalog!(SEEK_MONITORS);
