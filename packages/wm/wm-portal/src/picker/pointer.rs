//! Pointer handling of the picker dialog.
use super::{
    data::Catalog,
    hit::{Hit, hit_test},
    keys::Reply,
    layout::Layout,
    model::{Choice, EmptyAction, Model, Tab, Zone},
    paint_side,
    ui::input::Pointer,
};

use crate::grants::source::UltrawidePart::{self, Center, Left, Right};

pub const PARTS: [UltrawidePart; 3] = [Center, Left, Right];

pub fn pointer(
    model: &mut Model,
    catalog: &Catalog,
    layout: &Layout,
    hover: &mut Option<Hit>,
    event: Pointer,
) -> Reply {
    match event {
        Pointer::Move(_, y) if model.scrollbar_drag => scroll_to(model, layout, y),
        Pointer::Move(x, y) => {
            let now = hit_test(layout, model, catalog, x, y);

            if now == *hover {
                return Reply::None;
            }

            *hover = now;
            Reply::Redraw
        }
        Pointer::Leave => {
            model.scrollbar_drag = false;

            if hover.take().is_some() {
                Reply::Redraw
            } else {
                Reply::None
            }
        }
        Pointer::Scroll(delta) => {
            if model.options_open
                || !matches!(*hover, Some(Hit::Card(_) | Hit::Grid | Hit::Scrollbar))
            {
                return Reply::None;
            }

            let next =
                layout
                    .grid
                    .scroll_rows(model.item_count(catalog), layout.scroll, delta.signum());
            *hover = Some(Hit::Grid);
            scroll(model, layout, next)
        }
        Pointer::Down(x, y) => {
            let hit = hit_test(layout, model, catalog, x, y);

            if model.options_open
                && !matches!(hit, Some(Hit::Setting(_) | Hit::Option(_) | Hit::Popup))
            {
                model.close_options();
                *hover = hit;
                return Reply::Redraw;
            }

            let Some(hit) = hit else {
                if std::mem::take(&mut model.filtering) {
                    return Reply::Redraw;
                }

                return Reply::None;
            };

            *hover = Some(hit);

            if hit == Hit::Scrollbar {
                model.scrollbar_drag = true;
                return scroll_to(model, layout, y);
            }

            click(model, catalog, hit)
        }
        Pointer::Up(..) => {
            model.scrollbar_drag = false;
            Reply::None
        }
    }
}

fn scroll_to(model: &mut Model, layout: &Layout, y: i32) -> Reply {
    let fraction = (y - layout.scrollbar.y) as f32 / layout.scrollbar.height.max(1) as f32;
    let last = layout.row_at(layout.max_scroll);
    let row = (fraction * last as f32).round() as i32;

    if model.scroll_row == row.clamp(0, last) {
        return Reply::None;
    }

    model.scroll_row = row.clamp(0, last);

    Reply::Redraw
}

fn scroll(model: &mut Model, layout: &Layout, next: i32) -> Reply {
    if layout.scroll == next {
        return Reply::None;
    }

    model.scroll_row = layout.row_at(next);

    Reply::Redraw
}

fn click(model: &mut Model, catalog: &Catalog, hit: Hit) -> Reply {
    if hit != Hit::Filter {
        model.filtering = false;
    }

    match hit {
        Hit::Tab(index) => model.switch_tab(Tab::from_index(index), catalog),
        Hit::Card(index) => {
            if let Some(choice) = model.item_choice(catalog, index) {
                model.choice = Some(choice);
                model.focus = index;
                model.zone = Zone::Grid;
            }
        }
        Hit::Chip(slot) => {
            if let Some(output) = catalog
                .outputs
                .iter()
                .find(|output| output.mode.ultrawide())
            {
                model.choice = Some(Choice::Ultrawide(output.name.clone(), PARTS[slot]));
                model.zone = Zone::Grid;
            }
        }
        Hit::Options => {
            model.options_open = true;
            model.zone = Zone::Options;
            model.footer = 0;
        }
        Hit::Setting(slot) => paint_side::activate(model, slot),
        Hit::Option(option) => paint_side::choose(model, option),
        Hit::Popup | Hit::Grid | Hit::Scrollbar => {}
        Hit::Empty(EmptyAction::ClearFilter) => {
            model.filter.clear();
            model.first_source(catalog);
        }
        Hit::Empty(EmptyAction::ShareScreen) => model.switch_tab(Tab::Screens, catalog),
        Hit::Empty(EmptyAction::DrawRegion) | Hit::RegionButton => return Reply::DrawRegion,
        Hit::Filter => {
            model.filtering = true;
            model.zone = Zone::Grid;
        }
        Hit::Cancel => return Reply::Cancel,
        Hit::Primary => {
            return if model.can_share(catalog) {
                Reply::Share
            } else {
                Reply::None
            };
        }
    }

    Reply::Redraw
}
