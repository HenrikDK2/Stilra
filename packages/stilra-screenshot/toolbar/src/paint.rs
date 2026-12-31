use screenshot_annotations::{HistoryAvailability, Point, Tool};
use stilra_ui::{
    Brush, IconKind, Rgba,
    interact::State,
    widgets::{Button, Kind, Toolbar as Frame, Tooltip},
};

use crate::{Action, Controls, DELAY_LABELS, DELAYS, Mode, OptionsMenu, Toolbar};

pub struct Style<'a, F: Fn(Action) -> f32> {
    pub mode: Mode,
    pub tool: Tool,
    pub color: Rgba,
    pub width: i32,
    pub pointer: Option<Point>,
    pub feedback: F,
    pub focus: Option<usize>,
    pub history: HistoryAvailability,
    pub controls: Controls,
    pub folder: &'a str,
}

impl Toolbar {
    pub fn paint<F: Fn(Action) -> f32>(&self, brush: &mut Brush, model: Style<'_, F>) {
        self.frame.paint(brush);

        let role = if self.popup.is_some() {
            Kind::Secondary
        } else {
            Kind::Plain
        };

        for divider in self.dividers.into_iter().flatten() {
            Frame::divider(brush, divider);
        }

        let hover = model
            .pointer
            .and_then(|point| self.hit(point))
            .map(|(index, _)| index);
        let state = |index, action: Action| State {
            hover: hover == Some(index),
            pressed: false,
            focus: model.focus == Some(index),
            selected: match action {
                Action::Mode(mode) => mode == model.mode,
                Action::Tool(tool) => tool == model.tool && !model.controls.cropping(),
                Action::Crop => model.controls.cropping(),
                Action::Options => model.controls.options != OptionsMenu::Closed,
                _ => false,
            },
            disabled: !action.enabled(model.controls, model.history),
        };

        let mut tooltip = None;
        let items = self.items();

        for (index, &(rect, action)) in items.iter().enumerate() {
            if matches!(
                action,
                Action::Delay | Action::ChooseDelay(_) | Action::Pointer | Action::Destination
            ) {
                continue;
            }

            let info = action.info();
            let item = state(index, action);
            // A labelled button centres its natural width even in a smaller
            // cell. Keep the full label in the hover and keyboard tooltip.
            let compact_mode =
                matches!(action, Action::Mode(_)) && rect.width < self.mode_widths[index];
            let slot = index * 2 + 8;
            let tint = (model.feedback)(action);

            if (item.hover || item.focus)
                && !item.disabled
                && (info.hint || compact_mode)
                && !(self.context.is_some() && item.selected)
                && !(action == Action::Options && item.selected)
            {
                tooltip = Some((rect, info.label));
            }

            match action {
                Action::Save => {
                    let split = rect.union(items[index + 1].0);
                    Button::toolbar_icon(split, IconKind::Save, slot)
                        .label("Save")
                        .kind(role)
                        .split(state(index + 1, Action::SaveAs))
                        .toolbar_feedback(tint, (model.feedback)(Action::SaveAs))
                        .paint(brush, item)
                }
                Action::Copy => Button::toolbar_icon(rect, IconKind::Copy, slot)
                    .label("Copy")
                    .toolbar_feedback(tint, 0.0)
                    .paint(brush, item),
                Action::Mode(_) => {
                    if let Some(icon) = info.icon {
                        Button::toolbar_icon(rect, icon, slot)
                            .label(if compact_mode { "" } else { info.label })
                            .kind(role)
                            .toolbar_feedback(tint, 0.0)
                            .paint(brush, item);
                    }
                }
                Action::SaveAs => {}
                _ => {
                    if let Some(icon) = info.icon {
                        let button =
                            Button::toolbar_icon(rect, icon, slot).toolbar_feedback(tint, 0.0);

                        let button = if action == Action::Options {
                            button
                        } else {
                            button.kind(role)
                        };
                        button.paint(brush, item);
                    }
                }
            }
        }

        self.paint_options(brush, &model, state);

        if let Some(context) = self.context {
            context.paint(brush, &model, model.focus.and_then(|index| self.at(index)));
        }

        if let Some((rect, label)) = tooltip {
            Tooltip::new(label).above(brush, rect, self.bounds);
        }
    }

    fn paint_options<F: Fn(Action) -> f32>(
        &self,
        brush: &mut Brush,
        model: &Style<'_, F>,
        state: impl Fn(usize, Action) -> State,
    ) {
        if let Some(popup) = self.popup {
            popup.paint(brush);
            let state_for = |action| {
                self.index(action)
                    .map_or_else(State::default, |index| state(index, action))
            };

            let delay = Self::delay_field(popup, self.bounds);
            let selected = DELAYS
                .iter()
                .position(|&value| value == model.controls.delay)
                .unwrap_or_default();
            let mut field = state_for(Action::Delay);
            let row = |action| popup.row_feedback((model.feedback)(action));
            row(Action::Delay).label(brush, 0, "Delay", field);
            field.selected = self.delay.is_some();
            field.hover = false;
            field.focus = false;
            delay.paint(brush, DELAY_LABELS[selected], field);
            row(Action::Pointer).switch(
                brush,
                1,
                "Cursor",
                model.controls.pointer,
                state_for(Action::Pointer),
            );
            row(Action::Destination).folder(
                brush,
                2,
                "Save location",
                model.folder,
                state_for(Action::Destination),
            );

            if self.delay.is_some() {
                delay.paint_menu_feedback(
                    brush,
                    selected,
                    |index| state_for(Action::ChooseDelay(index)),
                    |index| DELAY_LABELS[index],
                    |index| Some((model.feedback)(Action::ChooseDelay(index))),
                );
            }
        }
    }
}
