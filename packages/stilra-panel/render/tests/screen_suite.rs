//! Integration test suite for `panel-render`'s `Screen`, rail painting, reflow, glass damage,
//! idle trim, and drawer cards/media.

use panel_dashboard::drawer::tiles::MEDIA;
use panel_media::Transport;
use panel_rail_tray::widgets::{Plan, Rail};
use panel_render::{
    Screen, damage,
    drawer::*,
    popup::{Control, Detail},
};
use panel_session::{Desktop, Launches, config::DockMotion, providers::Demo};
use stilra_ui::Scale;

pub(crate) fn test_screen() -> Screen {
    let mut screen = Screen::default();
    let plan = Plan {
        numbers: vec![1, 2, 3],
        ..Plan::default()
    };
    let rail = Rail::new(1080, plan, &Desktop::default(), &Demo);
    screen.dirty = vec![false; rail.widgets.len() + 1];
    screen.rail = Some(rail);
    screen
}

#[path = "screen_suite/card_rows_tests.rs"]
mod card_rows_tests;
#[path = "screen_suite/glass_tests.rs"]
mod glass_tests;
#[path = "screen_suite/idle_tests.rs"]
mod idle_tests;
#[path = "screen_suite/media_tests.rs"]
mod media_tests;
#[path = "screen_suite/paint_tests.rs"]
mod paint_tests;
#[path = "screen_suite/section_height_tests.rs"]
mod section_height_tests;
