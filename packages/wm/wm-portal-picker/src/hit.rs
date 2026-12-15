//! Hit testing follows paint order, including overlapping popover rows.
use stilra_ui::interact::{PointerHit, ResizeCursor};

use super::{
    data::Catalog,
    layout::Layout,
    model::{EmptyAction, Model, Tab},
    paint_side,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    Card(usize),
    Grid,
    Chip(usize),
    Options,
    Setting(usize),
    Option(usize),
    Popup,
    Scrollbar,
    Empty(EmptyAction),
    RegionButton,
    Filter,
    Cancel,
    Primary,
}

pub fn hit_test(layout: &Layout, model: &Model, catalog: &Catalog, x: i32, y: i32) -> Option<Hit> {
    if model.options_open {
        if let Some((setting, menu)) = paint_side::active_menu(model, layout)
            && menu.menu_area().is_some_and(|area| area.contains(x, y))
        {
            return Some(
                menu.options(setting.value(model))
                    .find(|(_, option)| option.contains(x, y))
                    .map_or(Hit::Popup, |(index, _)| Hit::Option(index)),
            );
        }

        if layout.popup.area().contains(x, y) {
            return Some(
                (0..model.visible_settings().len())
                    .find(|&index| layout.popup.row(index as i32).contains(x, y))
                    .map_or(Hit::Popup, Hit::Setting),
            );
        }
    }

    if let Some(index) = layout
        .tabs
        .iter()
        .position(|tab| tab.is_some_and(|area| area.contains(x, y)))
    {
        return Some(Hit::Tab(index));
    }

    for (area, hit) in [
        (layout.options, Hit::Options),
        (layout.cancel, Hit::Cancel),
        (layout.primary, Hit::Primary),
    ] {
        if area.contains(x, y) {
            return Some(hit);
        }
    }

    if layout.filter.is_some_and(|area| area.contains(x, y)) {
        return Some(Hit::Filter);
    }

    let count = model.item_count(catalog);

    if layout.max_scroll > 0 && layout.scrollbar.inset(-4).contains(x, y) {
        return Some(Hit::Scrollbar);
    }

    match model.tab {
        Tab::Region => {
            return layout
                .region_button
                .contains(x, y)
                .then_some(Hit::RegionButton);
        }
        Tab::Windows if count == 0 => {
            let actions = model.empty_actions();
            let first = 3 - actions.len();
            return actions.iter().enumerate().find_map(|(slot, &action)| {
                layout.empty[first + slot]
                    .contains(x, y)
                    .then_some(Hit::Empty(action))
            });
        }
        Tab::Screens if catalog.outputs.iter().any(|out| out.mode.ultrawide()) => {
            if let Some(index) = layout.chips.iter().position(|area| area.contains(x, y)) {
                return Some(Hit::Chip(index));
            }
        }
        _ => {}
    }

    layout
        .grid
        .hit(x, y, layout.scroll, count)
        .map(Hit::Card)
        .or_else(|| layout.grid.area().contains(x, y).then_some(Hit::Grid))
}

/// Resolve enabled actions and dedicated gestures from the same geometry.
pub fn pointer_hit(model: &Model, catalog: &Catalog, hit: Option<Hit>) -> PointerHit<Hit> {
    if model.scrollbar_drag.is_some() {
        return PointerHit::Resize(ResizeCursor::Vertical);
    }

    match hit {
        Some(action @ (Hit::Setting(_) | Hit::Option(_))) => PointerHit::Action(action),
        _ if model.options_open => PointerHit::None,
        Some(Hit::Scrollbar) => PointerHit::Resize(ResizeCursor::Vertical),
        Some(Hit::Filter) => PointerHit::Text,
        Some(Hit::Primary) if !model.can_share(catalog) => PointerHit::None,
        Some(Hit::Card(index))
            if model.tab == Tab::Windows
                && catalog.toplevels.iter().any(|top| top.excluded())
                && model
                    .cards(catalog)
                    .get(index)
                    .is_none_or(|card| card.toplevel.excluded()) =>
        {
            PointerHit::None
        }

        Some(
            action @ (Hit::Tab(_)
            | Hit::Card(_)
            | Hit::Chip(_)
            | Hit::Options
            | Hit::Empty(_)
            | Hit::RegionButton
            | Hit::Cancel
            | Hit::Primary),
        ) => PointerHit::Action(action),
        _ => PointerHit::None,
    }
}
