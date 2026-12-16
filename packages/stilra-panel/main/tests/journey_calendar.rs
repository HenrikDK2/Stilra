//! The clock opens a calendar beside the rail; its arrows and Home move between months,
//! a click outside and Escape close it.

use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{click, panel_control};
use stilra_journey::{BUTTON_LEFT, Control, Frame, Input, Journey, Meta, Options, Pixels};

const PANEL_CALENDAR: Meta = Meta {
    name: "panel_calendar",
    risk: "the clock does not open the calendar, the calendar crosses the rail gap, an arrow \
           moves the wrong month, Home does not return to this month, the wheel steps the \
           wrong way, or it stays open after a click outside or Escape",
    doc: "docs/usage/panel.md#system-controls",
    paths: &["packages/stilra-panel/main"],
    replaces: "python journey panel_calendar.py (navigation, wheel, keyboard and dismissal; \
                frost and week-numbering reload not ported)",
    ..Meta::DEFAULT
};

const CLOCK: (i32, i32) = (36, 764);
const CALENDAR: Rect = [80, 465, 332, 332];
/// The rail gap beyond the calendar's shadow (`POPOVER_SHADOW`, 3 px) it must leave alone.
const GAP: Rect = [72, 465, 5, 332];
/// The shadow strip beside the calendar: it only darkens the wallpaper.
const SHADOW: Rect = [77, 465, 3, 332];
const TITLE: Rect = [92, 566, 120, 22];
const NEXT: (i32, i32) = (384, 576);
const PREVIOUS: (i32, i32) = (352, 576);
const OUTSIDE: (i32, i32) = (700, 300);

fn changed(now: &Frame, from: &Frame, area: Rect) -> bool {
    frame::max_difference(now, from, area) > 15
}

fn same(now: &Frame, earlier: &Frame, area: Rect) -> bool {
    frame::max_difference(now, earlier, area) <= 3
}

#[test]
fn panel_calendar() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&PANEL_CALENDAR, options, |journey: &mut Journey| {
        let panel = journey.launch(env!("CARGO_BIN_EXE_stilra-panel"), &[]);
        journey.until("the rail", |j| j.layer("panel").is_some());
        let closed = journey.until_frame("the rail clock", |f| {
            f.pixels([8, 740, 56, 48])
                .filter(|&(_, _, p): &(i32, i32, [u8; 3])| p[0] > 200)
                .count()
                > 20
        });

        click(journey, CLOCK, BUTTON_LEFT);
        let open = journey.until_frame("the calendar", |f| {
            frame::max_difference(f, &closed, CALENDAR) > 40
        });
        assert!(
            frame::max_difference(&open, &closed, GAP) <= 12,
            "the calendar leaves the rail gap alone"
        );
        assert!(
            open.pixels(SHADOW)
                .zip(closed.pixels(SHADOW))
                .all(|((_, _, now), (_, _, was))| (0..3).all(|c| now[c] <= was[c])),
            "the calendar's shadow only darkens the wallpaper beside it"
        );

        // The next arrow moves a month on, the previous arrow back.
        click(journey, NEXT, BUTTON_LEFT);
        let next = journey.until_frame("the next month", |f| changed(f, &open, TITLE));
        click(journey, PREVIOUS, BUTTON_LEFT);
        journey.until_frame("this month again", |f| same(f, &open, TITLE));

        // Home returns from another month with the keyboard.
        click(journey, NEXT, BUTTON_LEFT);
        journey.until_frame("the next month again", |f| changed(f, &open, TITLE));
        journey.key("Home");
        journey.until_frame("Home to show this month", |f| same(f, &open, TITLE));

        // The wheel over the calendar steps months: down goes forward, up comes back,
        // and a wheel outside the calendar changes nothing.
        journey.pointer_to(246.0, 700.0);
        journey.input(Input::Wheel { notches: -1 });
        journey.until_frame("the wheel to show the next month", |f| {
            same(f, &next, TITLE)
        });
        journey.input(Input::Wheel { notches: 1 });
        journey.until_frame("the wheel to come back", |f| same(f, &open, TITLE));
        journey.pointer_to(700.0, 300.0);
        journey.input(Input::Wheel { notches: -1 });
        journey.frames(30);
        assert!(
            same(&journey.frame(), &open, TITLE),
            "a wheel outside the calendar changed the month"
        );

        // A click outside closes it, and the clock opens it again for Escape.
        click(journey, OUTSIDE, BUTTON_LEFT);
        journey.until_frame("the calendar to close", |f| {
            frame::max_difference(f, &closed, CALENDAR) <= 3
        });
        click(journey, CLOCK, BUTTON_LEFT);
        journey.until_frame("the calendar again", |f| {
            frame::max_difference(f, &closed, CALENDAR) > 40
        });
        journey.key("Escape");
        journey.until_frame("Escape to close it", |f| {
            frame::max_difference(f, &closed, CALENDAR) <= 3
        });
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
}

stilra_journey::catalog!(PANEL_CALENDAR);
