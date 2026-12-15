//! Pointer handling of the picker dialog.
use super::{
    data::Catalog,
    hit::{Hit, hit_test, pointer_hit},
    keys::Reply,
    layout::Layout,
    model::{Choice, EmptyAction, Model, Tab, Zone},
    paint_side,
    ui::input::Pointer,
};

use stilra_ui::{
    interact::{PointerFeedback, PointerHit},
    scroll::thumb::Drag,
};

use crate::source::UltrawidePart::{self, Center, Left, Right};

pub const PARTS: [UltrawidePart; 3] = [Center, Left, Right];

#[derive(Default)]
pub struct PickerPointer {
    pub hover: Option<Hit>,
    pub feedback: PointerFeedback<Hit>,
}

impl PickerPointer {
    pub fn cancel(&mut self) {
        self.feedback.track(None, stilra_wlclient::monotonic_ns());
    }
}

pub fn pointer(
    model: &mut Model,
    catalog: &Catalog,
    layout: &Layout,
    pointer: &mut PickerPointer,
    event: Pointer,
) -> Reply {
    if let Pointer::Move(_, y) = event
        && let Some(drag) = model.scrollbar_drag
    {
        return scroll_to(model, layout, drag, y);
    }

    let finished_drag = matches!(event, Pointer::Up(..)) && model.scrollbar_drag.take().is_some();
    let raw = match event {
        Pointer::Move(x, y) | Pointer::Down(x, y) | Pointer::Up(x, y) => {
            hit_test(layout, model, catalog, x, y)
        }
        Pointer::Scroll(_) => pointer.hover,
        Pointer::Leave => None,
    };

    let hit = pointer_hit(model, catalog, raw);
    let (changed, action) = if raw == Some(Hit::Scrollbar)
        && matches!(hit, PointerHit::Resize(_))
        && !matches!(event, Pointer::Scroll(_))
    {
        pointer.feedback.take_press();
        let changed = pointer.feedback.update(
            raw,
            matches!(event, Pointer::Down(..)),
            stilra_wlclient::monotonic_ns(),
        );
        (changed, None)
    } else {
        event.feedback(&mut pointer.feedback, |_, _| hit)
    };

    match event {
        Pointer::Move(..) => redraw_if(changed | (pointer.hover != raw), pointer, raw),
        Pointer::Leave => {
            model.scrollbar_drag = None;

            redraw_if(changed | pointer.hover.is_some(), pointer, None)
        }
        Pointer::Scroll(frame) => scroll_frame(model, layout, pointer, frame),
        Pointer::Down(_, y) => {
            let hit = raw;

            if model.options_open
                && !matches!(hit, Some(Hit::Setting(_) | Hit::Option(_) | Hit::Popup))
            {
                model.close_options();
                pointer.hover = hit;
                return Reply::Redraw;
            }

            let Some(hit) = hit else {
                if std::mem::take(&mut model.filtering) {
                    return Reply::Redraw;
                }

                return Reply::None;
            };

            pointer.hover = Some(hit);

            if hit == Hit::Scrollbar {
                model.scrolling.grab(stilra_wlclient::monotonic_ns());
                model.scrollbar_drag =
                    Drag::begin(layout.scrollbar, layout.scroll, layout.max_scroll, y);
                if let Some(drag) = model.scrollbar_drag {
                    scroll_to(model, layout, drag, y);
                }
                return Reply::Redraw;
            }

            if hit == Hit::Filter || matches!(hit, Hit::Grid | Hit::Popup) {
                return click(model, catalog, hit);
            }

            redraw_if(changed, pointer, raw)
        }
        Pointer::Up(..) => {
            if let Some(action) = action {
                pointer.hover = raw;
                return click(model, catalog, action);
            }

            redraw_if(
                finished_drag | changed | (pointer.hover != raw),
                pointer,
                raw,
            )
        }
    }
}

fn redraw_if(changed: bool, pointer: &mut PickerPointer, hover: Option<Hit>) -> Reply {
    pointer.hover = hover;

    if changed { Reply::Redraw } else { Reply::None }
}

fn scroll_frame(
    model: &mut Model,
    layout: &Layout,
    pointer: &mut PickerPointer,
    frame: stilra_wlclient::PointerEvent,
) -> Reply {
    if model.options_open
        || model.scrollbar_drag.is_some()
        || !matches!(
            pointer.hover,
            Some(Hit::Card(_) | Hit::Grid | Hit::Scrollbar)
        )
    {
        return Reply::None;
    }

    let mut offset = layout.scroll;
    let moved = model
        .scrolling
        .input(&mut offset, layout.max_scroll, model.glide.smooth(), frame);
    model.scroll = offset;
    let reply = if moved { Reply::Redraw } else { Reply::None };

    if reply == Reply::Redraw && pointer.hover != Some(Hit::Scrollbar) {
        pointer.cancel();
        pointer.hover = Some(Hit::Grid);
    }

    reply
}

fn scroll_to(model: &mut Model, layout: &Layout, drag: Drag, y: i32) -> Reply {
    let next = drag.offset(layout.scrollbar, layout.max_scroll, y);

    if model.scroll == next {
        return Reply::None;
    }

    model.scroll = next;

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

#[cfg(test)]
mod tests;
