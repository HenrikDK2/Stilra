//! Keyboard input for sources, filter, actions and Options.
use super::{
    data::Catalog,
    layout::Layout,
    model::{Model, Tab, Zone},
    paint_side,
    ui::input::Key,
};

use stilra_keymap::keysyms::{
    BACKSPACE, DELETE, DOWN, ESCAPE, ISO_LEFT_TAB, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB, UP,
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
    let backwards = key.mods.shift() || key.sym == ISO_LEFT_TAB;

    if model.options_open {
        return options(model, layout, key.sym, backwards);
    }

    if key.mods.ctrl()
        && let Some(digit @ '1'..='3') = key.text
    {
        model.switch_tab(Tab::from_index(digit as usize - '1' as usize), catalog);
        return Reply::Redraw;
    }

    if model.filtering
        && !matches!(
            key.sym,
            ESCAPE | RETURN | KP_ENTER | UP | DOWN | TAB | ISO_LEFT_TAB
        )
        && (!matches!(key.sym, LEFT | RIGHT) || key.mods.ctrl() || key.mods.shift())
    {
        return edit_filter(model, catalog, key);
    }

    match key.sym {
        ESCAPE if model.filtering || !model.filter.is_empty() => {
            model.filter.clear();
            model.filtering = false;
            model.first_source(catalog);
            Reply::Redraw
        }
        ESCAPE => Reply::Cancel,
        RETURN | KP_ENTER => enter(model, catalog),
        TAB | ISO_LEFT_TAB => {
            model.filtering = false;
            tab(model, backwards);
            Reply::Redraw
        }
        LEFT => arrow(model, catalog, layout, Step::Left),
        RIGHT => arrow(model, catalog, layout, Step::Right),
        UP => arrow(model, catalog, layout, Step::Up),
        DOWN => arrow(model, catalog, layout, Step::Down),
        SPACE if model.zone == Zone::Footer => enter(model, catalog),
        _ if key.mods.ctrl() || key.mods.alt() || key.mods.logo() => Reply::None,
        _ if model.tab == Tab::Windows
            && model.has_filter(catalog)
            && key.text.is_some_and(|text| !text.is_control()) =>
        {
            model.filtering = true;
            model.zone = Zone::Grid;
            edit_filter(model, catalog, key)
        }

        _ => {
            let Some(digit @ '1'..='9') = key.text else {
                return Reply::None;
            };

            select(model, catalog, layout, digit as usize - '1' as usize)
        }
    }
}

fn edit_filter(model: &mut Model, catalog: &Catalog, key: &Key) -> Reply {
    if !stilra_app::text_field::key_parts(&mut model.filter, key.sym, key.text, key.mods) {
        return Reply::None;
    }

    if matches!(key.sym, BACKSPACE | DELETE)
        || (!key.mods.ctrl() && key.text.is_some_and(|text| !text.is_control()))
    {
        model.first_source(catalog);
    }

    Reply::Redraw
}

fn options(model: &mut Model, layout: &Layout, sym: u32, backwards: bool) -> Reply {
    if let Some((setting, _)) = paint_side::active_menu(model, layout) {
        match sym {
            ESCAPE => model.dropdown = None,
            UP => model.dropdown_focus = model.dropdown_focus.saturating_sub(1),
            DOWN => {
                model.dropdown_focus = (model.dropdown_focus + 1).min(setting.choices().len() - 1)
            }
            RETURN | KP_ENTER | SPACE => paint_side::choose(model, model.dropdown_focus),
            TAB | ISO_LEFT_TAB => {
                model.close_options();
                tab(model, backwards);
            }
            _ => return Reply::None,
        }
    } else {
        match sym {
            ESCAPE => model.close_options(),
            RETURN | KP_ENTER | SPACE => paint_side::activate(model, model.option_focus),
            UP => model.option_focus = model.option_focus.saturating_sub(1),
            DOWN => {
                model.option_focus =
                    (model.option_focus + 1).min(model.visible_settings().len() - 1)
            }
            TAB | ISO_LEFT_TAB => {
                model.close_options();
                tab(model, backwards);
            }
            _ => return Reply::None,
        }
    }

    Reply::Redraw
}

fn enter(model: &mut Model, catalog: &Catalog) -> Reply {
    match (model.tab, model.zone, model.footer) {
        (_, Zone::Footer, 0) => {
            model.options_open = true;
            model.zone = Zone::Options;
            Reply::Redraw
        }
        (_, Zone::Footer, 1) => Reply::Cancel,
        (Tab::Region, Zone::Grid, _) if !model.can_share(catalog) => Reply::DrawRegion,
        _ if model.can_share(catalog) => Reply::Share,
        _ => Reply::None,
    }
}

fn arrow(model: &mut Model, catalog: &Catalog, layout: &Layout, step: Step) -> Reply {
    if model.zone == Zone::Footer {
        model.footer = match step {
            Step::Left | Step::Up => model.footer.saturating_sub(1),
            Step::Right | Step::Down => (model.footer + 1).min(2),
        };
        return Reply::Redraw;
    }

    let count = model.item_count(catalog);
    let mut index = model.focus.min(count.saturating_sub(1));

    loop {
        let next = layout.grid.step(index, count, step);

        if next == index || model.item_choice(catalog, next).is_some() {
            return select(model, catalog, layout, next);
        }

        index = next;
    }
}

fn select(model: &mut Model, catalog: &Catalog, layout: &Layout, index: usize) -> Reply {
    let Some(choice) = model.item_choice(catalog, index) else {
        return Reply::None;
    };

    model.focus = index;
    model.choice = Some(choice);
    model.zone = Zone::Grid;
    let mut offset = layout.scroll;
    model.scrolling.reveal(
        &mut offset,
        layout.max_scroll,
        model.glide.smooth(),
        stilra_wlclient::monotonic_ns(),
        |goal| layout.grid.reveal(index, goal),
    );
    model.scroll = offset;

    Reply::Redraw
}

fn tab(model: &mut Model, backwards: bool) {
    let current = if model.zone == Zone::Grid {
        0
    } else {
        model.footer + 1
    };
    let next = (current + if backwards { 3 } else { 1 }) % 4;

    if next == 0 {
        model.zone = Zone::Grid;
    } else {
        model.zone = Zone::Footer;
        model.footer = next - 1;
    }
}
