//! What the pointer is over, for hover, focus and clicks.
use super::{
    data::Catalog,
    layout::Layout,
    model::{EmptyAction, Model, Tab},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    Card(usize),
    Display(usize),
    Chip(usize),
    Setting(usize),
    Remember(usize),
    Empty(EmptyAction),
    RegionButton,
    Filter,
    Cancel,
    Primary,
}

pub fn hit_test(layout: &Layout, model: &Model, catalog: &Catalog, x: i32, y: i32) -> Option<Hit> {
    if let Some(index) = layout.tabs.iter().position(|tab| tab.contains(x, y)) {
        return Some(Hit::Tab(index));
    }

    if layout.primary.contains(x, y) {
        return Some(Hit::Primary);
    }

    if layout.cancel.contains(x, y) {
        return Some(Hit::Cancel);
    }

    if let Some(index) = layout
        .remember_cells()
        .iter()
        .position(|cell| cell.contains(x, y))
        && model.context.remember
    {
        return Some(Hit::Remember(index));
    }

    if let Some(index) = layout
        .settings
        .iter()
        .position(|(_, row)| row.contains(x, y))
    {
        return Some(Hit::Setting(index));
    }

    match model.tab {
        Tab::Windows => windows(layout, model, catalog, x, y),
        Tab::Screens => screens(layout, x, y),
        Tab::Region => layout
            .region_button
            .contains(x, y)
            .then_some(Hit::RegionButton),
    }
}

fn windows(layout: &Layout, model: &Model, catalog: &Catalog, x: i32, y: i32) -> Option<Hit> {
    if layout.filter.contains(x, y) {
        return Some(Hit::Filter);
    }

    let count = model.cards(catalog).len();

    if count == 0 {
        let actions = model.empty_actions();
        let first = 3 - actions.len();

        return actions.iter().enumerate().find_map(|(slot, action)| {
            layout.empty[first + slot]
                .contains(x, y)
                .then_some(Hit::Empty(*action))
        });
    }

    layout.grid.hit(x, y, layout.scroll, count).map(Hit::Card)
}

fn screens(layout: &Layout, x: i32, y: i32) -> Option<Hit> {
    if let Some(index) = layout
        .chips
        .iter()
        .position(|(_, _, rect)| rect.contains(x, y))
    {
        return Some(Hit::Chip(index));
    }

    layout
        .displays
        .iter()
        .position(|rect| rect.contains(x, y))
        .map(Hit::Display)
}
