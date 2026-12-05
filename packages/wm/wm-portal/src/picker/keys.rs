//! Keyboard handling of the picker dialog.
use super::{
    data::Catalog,
    layout::Layout,
    model::{Model, Tab, Zone},
    ui::input::Key,
};

use stilra_keymap::keysyms::{
    BACKSPACE, DOWN, ESCAPE, ISO_LEFT_TAB, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB, UP,
};

use stilra_ui::grid::Step;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    None,
    Redraw,
    Share,
    Cancel,
    DrawRegion,
}

pub fn key(model: &mut Model, catalog: &Catalog, layout: &Layout, key: &Key) -> Reply {
    if model.filtering {
        return filtering(model, key);
    }

    if key.mods.ctrl() {
        return match key.text {
            Some(digit @ '1'..='3') => {
                model.switch_tab(Tab::from_index(digit as usize - '1' as usize));
                Reply::Redraw
            }
            _ => Reply::None,
        };
    }

    match key.sym {
        ESCAPE if !model.filter.is_empty() => {
            model.filter.clear();
            Reply::Redraw
        }
        ESCAPE => Reply::Cancel,
        RETURN | KP_ENTER => enter(model, catalog),
        TAB | ISO_LEFT_TAB => {
            cycle_zone(model, key.mods.shift() || key.sym == ISO_LEFT_TAB);
            Reply::Redraw
        }
        LEFT => arrow(model, catalog, layout, Step::Left),
        RIGHT => arrow(model, catalog, layout, Step::Right),
        UP => arrow(model, catalog, layout, Step::Up),
        DOWN => arrow(model, catalog, layout, Step::Down),
        SPACE => space(model, catalog),
        _ => character(model, catalog, key),
    }
}

fn filtering(model: &mut Model, key: &Key) -> Reply {
    match key.sym {
        ESCAPE => {
            model.filter.clear();
            model.filtering = false;
        }
        RETURN | KP_ENTER | DOWN => model.filtering = false,
        BACKSPACE => {
            model.filter.pop();
        }
        _ => {
            if let Some(ch) = key.text.filter(|ch| !ch.is_control()) {
                model.filter.push(ch);
            }
        }
    }

    model.focus = 0;
    model.scroll = 0;

    Reply::Redraw
}

fn character(model: &mut Model, catalog: &Catalog, key: &Key) -> Reply {
    match key.text {
        Some('/') if model.tab == Tab::Windows => {
            model.filtering = true;
            Reply::Redraw
        }
        Some(digit @ '1'..='9') => {
            let index = digit as usize - '1' as usize;

            if let Some(choice) = model.item_choice(catalog, index) {
                model.choice = Some(choice);
                model.focus = index;
                model.zone = Zone::Grid;
            }

            Reply::Redraw
        }
        _ => Reply::None,
    }
}

fn enter(model: &mut Model, catalog: &Catalog) -> Reply {
    match (model.tab, model.zone, model.footer) {
        (Tab::Region, Zone::Grid, _) if !model.can_share(catalog) => Reply::DrawRegion,
        (_, Zone::Footer, 1) => Reply::Cancel,
        (_, Zone::Grid, _) if model.choice.is_none() => {
            model.choice = model.item_choice(catalog, model.focus);

            share_if_ready(model, catalog)
        }
        _ => share_if_ready(model, catalog),
    }
}

fn share_if_ready(model: &Model, catalog: &Catalog) -> Reply {
    if model.can_share(catalog) {
        Reply::Share
    } else {
        Reply::None
    }
}

fn space(model: &mut Model, catalog: &Catalog) -> Reply {
    match model.zone {
        Zone::Grid => {
            if let Some(choice) = model.item_choice(catalog, model.focus) {
                model.choice = Some(choice);
            }
        }
        Zone::Options => {
            if let Some(&setting) = model.visible_settings().get(model.focus) {
                model.toggle(setting);
            }
        }
        Zone::Footer => return enter(model, catalog),
    }

    Reply::Redraw
}

fn arrow(model: &mut Model, catalog: &Catalog, layout: &Layout, step: Step) -> Reply {
    match model.zone {
        Zone::Grid => {
            let count = model.item_count(catalog);

            model.focus = match model.tab {
                Tab::Windows => layout.grid.step(model.focus, count, step),
                _ => linear(model.focus, count, step),
            };
            model.scroll = layout.grid.reveal(model.focus, model.scroll);
        }
        Zone::Options => {
            let count = model.visible_settings().len();

            match step {
                Step::Up | Step::Down => model.focus = linear(model.focus, count, step),
                Step::Left | Step::Right => {
                    if let Some(&setting) = model.visible_settings().get(model.focus) {
                        model.toggle(setting);
                    }
                }
            }
        }
        Zone::Footer => match (step, model.footer) {
            (Step::Left, 0) | (Step::Right, 0) if model.context.remember => {
                let delta = if step == Step::Left { 2 } else { 1 };

                model.remember = (model.remember + delta) % 3;
            }
            (Step::Left, 2) => model.footer = 1,
            (Step::Right, 1) => model.footer = 2,
            (Step::Left, 1) if model.context.remember => model.footer = 0,
            (Step::Right, 0) => model.footer = 1,
            _ => {}
        },
    }

    Reply::Redraw
}

/// Previous or next index in a one-dimensional list; Left/Up go back.
fn linear(index: usize, count: usize, step: Step) -> usize {
    match step {
        Step::Left | Step::Up => index.saturating_sub(1),
        Step::Right | Step::Down => (index + 1).min(count.saturating_sub(1)),
    }
}

fn cycle_zone(model: &mut Model, backwards: bool) {
    let zones = [Zone::Grid, Zone::Options, Zone::Footer];
    let current = zones
        .iter()
        .position(|&zone| zone == model.zone)
        .unwrap_or(0);
    let next = if backwards {
        (current + 2) % 3
    } else {
        (current + 1) % 3
    };

    model.zone = zones[next];

    if model.zone == Zone::Footer {
        model.footer = if model.context.remember && backwards {
            0
        } else {
            2
        };
    }
}
