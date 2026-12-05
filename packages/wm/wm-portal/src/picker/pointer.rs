//! Pointer handling of the picker dialog.
use super::{
    data::Catalog,
    hit::{Hit, hit_test},
    keys::Reply,
    layout::Layout,
    model::{Choice, EmptyAction, Model, Tab, Zone},
    ui::input::Pointer,
};

/// Updates `hover` and the model for one pointer event.
pub fn pointer(
    model: &mut Model,
    catalog: &Catalog,
    layout: &Layout,
    hover: &mut Option<Hit>,
    event: Pointer,
) -> Reply {
    match event {
        Pointer::Move(x, y) => {
            let now = hit_test(layout, model, catalog, x, y);

            if now == *hover {
                return Reply::None;
            }

            *hover = now;
            Reply::Redraw
        }
        Pointer::Leave => {
            let changed = hover.take().is_some();

            if changed { Reply::Redraw } else { Reply::None }
        }
        Pointer::Scroll(delta) => {
            model.scroll = (model.scroll + delta).clamp(0, layout.max_scroll);
            Reply::Redraw
        }
        Pointer::Down(x, y) => match hit_test(layout, model, catalog, x, y) {
            Some(hit) => click(model, catalog, hit),
            None => Reply::None,
        },
        Pointer::Up(..) => Reply::None,
    }
}

fn click(model: &mut Model, catalog: &Catalog, hit: Hit) -> Reply {
    match hit {
        Hit::Tab(index) => model.switch_tab(Tab::from_index(index)),
        Hit::Card(index) | Hit::Display(index) => {
            if let Some(choice) = model.item_choice(catalog, index) {
                model.choice = Some(choice);
                model.focus = index;
                model.zone = Zone::Grid;
            }
        }
        Hit::Chip(slot) => {
            let chips = ultrawide_choices(catalog);

            model.choice = chips.get(slot).cloned();
        }
        Hit::Setting(slot) => {
            if let Some(&setting) = model.visible_settings().get(slot) {
                model.toggle(setting);
                model.zone = Zone::Options;
                model.focus = slot;
            }
        }
        Hit::Remember(index) => model.remember = index as u32,
        Hit::Empty(EmptyAction::ClearFilter) => model.filter.clear(),
        Hit::Empty(EmptyAction::ShareScreen) => model.switch_tab(Tab::Screens),
        Hit::Empty(EmptyAction::DrawRegion) | Hit::RegionButton => return Reply::DrawRegion,
        Hit::Filter => model.filtering = true,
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

/// Choices behind the ultrawide chips, in layout order.
fn ultrawide_choices(catalog: &Catalog) -> Vec<Choice> {
    use crate::grants::source::UltrawidePart::{Center, Left, Right};

    let Some(output) = catalog
        .outputs
        .iter()
        .find(|output| output.mode.ultrawide())
    else {
        return Vec::new();
    };

    [Center, Left, Right]
        .into_iter()
        .map(|part| Choice::Ultrawide(output.name.clone(), part))
        .collect()
}
