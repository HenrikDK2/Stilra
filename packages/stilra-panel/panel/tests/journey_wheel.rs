//! The wheel over a workspace pill steps the workspace (down forward, up back); a wheel
//! over blank rail space changes nothing.

use stilra_journey::panel::panel_control;
use stilra_journey::{Control, Input, Journey, Meta, Options};

const PANEL_WHEEL: Meta = Meta {
    name: "panel_wheel",
    risk: "the wheel over a workspace pill does not switch workspace or switches the wrong \
           way",
    doc: "docs/usage/panel.md#dock",
    paths: &["packages/stilra-panel/panel"],
    replaces: "no Python case: the scroll wheel could not be driven in the Python suite",
    ..Meta::DEFAULT
};

const PILL: (f64, f64) = (35.0, 24.0);
const BLANK: (f64, f64) = (35.0, 500.0);

#[test]
fn panel_wheel() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&PANEL_WHEEL, options, |journey: &mut Journey| {
        journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("the pills", |f| f.rgb(26, 24) != f.rgb(3, 24));
        assert_eq!(journey.workspace(), 0);

        journey.pointer_to(BLANK.0, BLANK.1);
        journey.input(Input::Wheel { notches: -1 });
        journey.frames(30);
        assert_eq!(journey.workspace(), 0, "blank rail space ignores the wheel");

        journey.pointer_to(PILL.0, PILL.1);
        journey.frames(2);
        journey.input(Input::Wheel { notches: -1 });
        journey.until("the wheel down to go to workspace 2", |j| {
            j.workspace() == 1
        });
        journey.input(Input::Wheel { notches: 1 });
        journey.until("the wheel up to come back", |j| j.workspace() == 0);
    });
}

stilra_journey::catalog!(PANEL_WHEEL);
