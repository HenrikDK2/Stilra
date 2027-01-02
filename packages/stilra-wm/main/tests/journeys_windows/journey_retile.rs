//! A growing tile must still show the old client's edge pixels.
use stilra_journey::{Control, Journey, Meta, Options, Pixels};

const RETILE: Meta = Meta {
    name: "retile_delayed_commit",
    risk: "a client that owes a larger buffer exposes the desktop in its growing tile",
    doc: "docs/usage/desktop.md#workspaces",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/main/src/commit",
        "packages/stilra-wm/surface-proto/src",
    ],
    replaces: "python layout_flow.py retile, with both a delayed and an unacknowledged smaller buffer",
    ..Meta::DEFAULT
};

fn check(journey: &mut Journey, mode: &str) {
    let client = journey.add_client();
    let old = journey.client(client).create_window("old", 0x3f3f3f);
    journey.until("first window", |j| j.windows().len() == 1);
    let resize = journey.flow(&["resize", "95", mode]);
    journey.until("resize client committed its half", |j| {
        j.app(resize).log().contains("committed 156x236")
    });
    journey.frames(2);
    let frame = journey.frame();
    assert!(frame.uniform([2, 2, 156, 236], [95; 3], 0));
    assert!(frame.uniform([162, 2, 156, 236], [63; 3], 0));

    journey.client(client).destroy_window(old);
    let event = if mode == "lazy" {
        "deferred 316x236"
    } else {
        "committed 140x236"
    };

    journey.until(event, |j| j.app(resize).log().contains(event));
    journey.frames(2);
    let whole = [2, 2, 316, 236];
    assert!(
        journey.frame().uniform(whole, [95; 3], 0),
        "missing {mode} resize padding"
    );

    if mode == "lazy" {
        journey.key("a");
        journey.until("client answered", |j| {
            j.app(resize).log().contains("committed 316x236")
        });
        journey.frames(1);
        assert!(journey.frame().uniform(whole, [95; 3], 0));
    }
}

#[test]
fn retile_delayed_commit() {
    exercise(&RETILE, "lazy");
}

const RETILE_SMALLER: Meta = Meta {
    name: "retile_smaller_unacknowledged_buffer",
    risk: "a client that commits a smaller buffer without acknowledging a larger configure exposes the desktop",
    ..RETILE
};

#[test]
fn retile_smaller_unacknowledged_buffer() {
    exercise(&RETILE_SMALLER, "late");
}

fn exercise(meta: &'static Meta, mode: &str) {
    let options = Options {
        size: (320, 240),
        config: "focus-indicator-style = outline\ngaps {\n inner = 0\n outer = 0\n}\n".into(),
        ..Options::default()
    };
    stilra_journey::run(meta, options, |journey| check(journey, mode));
}

stilra_journey::catalog!(RETILE, RETILE_SMALLER);
