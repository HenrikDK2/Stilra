use stilra_ui::{
    Brush, IconKind,
    interact::State,
    widgets::{IconSegmented, ToolbarButton, Tooltip},
};

use super::{Action, DELAY_LABELS, DELAYS, MODE_ICONS, MODES, OptionsMenu, Style, Toolbar};

impl Toolbar {
    pub fn paint(&self, brush: &mut Brush, model: Style<'_>) {
        brush.popover(self.bar, 14, false);

        if let Some(popup) = self.popup {
            popup.paint(brush);
        }

        for divider in self.dividers.into_iter().flatten() {
            ToolbarButton::divider(brush, divider.x, divider);
        }

        if !self.mode_area.is_empty() {
            let selected = MODES
                .iter()
                .position(|mode| *mode == model.mode)
                .unwrap_or_default();
            IconSegmented::new(MODE_ICONS, selected).paint(brush, self.mode_area, 0);
        }

        let hover = model
            .pointer
            .and_then(|point| self.hit(point))
            .map(|(index, _)| index);
        let state = |index, action| State {
            hover: hover == Some(index),
            focus: model.focus == Some(index),
            selected: match action {
                Action::Tool(tool) => tool == model.tool && !model.controls.cropping(),
                Action::Crop => model.controls.cropping(),
                Action::Options => model.controls.options != OptionsMenu::Closed,
                _ => false,
            },
            disabled: match action {
                Action::Undo => !model.history.0,
                Action::Redo => !model.history.1,
                Action::Capture => !model.can_capture,
                _ => false,
            },
            ..State::default()
        };

        let mut tooltip = None;

        for (index, &(rect, action)) in self.items.iter().enumerate() {
            if matches!(
                action,
                Action::Delay | Action::ChooseDelay(_) | Action::Pointer | Action::Destination
            ) {
                continue;
            }

            let info = action.info();
            let item = state(index, action);

            if item.hover && info.hint && !(self.context.is_some() && item.selected) {
                tooltip = Some((rect, info.label));
            }

            match action {
                Action::Save => {
                    ToolbarButton::new(rect.union(self.items[index + 1].0), IconKind::Save)
                        .label("Save")
                        .split()
                        .paint(brush, item, state(index + 1, Action::SaveAs), index * 2 + 8)
                }
                Action::Copy => ToolbarButton::new(rect, IconKind::Copy)
                    .label("Copy")
                    .paint(brush, item, State::default(), index * 2 + 8),
                Action::SaveAs | Action::Mode(_) => {
                    if item.focus && matches!(action, Action::Mode(_)) {
                        brush.painter.focus_ring_gap(rect, 7, 0, brush.theme);
                    }
                }
                _ => {
                    if let Some(icon) = info.icon {
                        ToolbarButton::new(rect, icon).paint(
                            brush,
                            item,
                            State::default(),
                            index * 2 + 8,
                        );
                    } else {
                        ToolbarButton::paint_label(
                            brush,
                            rect,
                            info.label,
                            action == Action::Capture,
                            item,
                        );
                    }
                }
            }
        }

        self.paint_options(brush, &model, state);

        if let Some(context) = self.context {
            context.paint(brush, &model);
        }

        if let Some((rect, label)) = tooltip {
            Tooltip::new(label).above(brush, rect, self.bounds);
        }
    }

    fn paint_options(
        &self,
        brush: &mut Brush,
        model: &Style<'_>,
        state: impl Fn(usize, Action) -> State,
    ) {
        if let Some(popup) = self.popup {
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
            popup.label(brush, 0, "Delay", field);
            field.selected = self.delay.is_some();
            field.hover = false;
            field.focus = false;
            delay.paint(brush, DELAY_LABELS[selected], field);
            popup.switch(
                brush,
                1,
                "Cursor",
                model.controls.pointer,
                state_for(Action::Pointer),
            );
            popup.folder(
                brush,
                2,
                "Save location",
                model.folder,
                state_for(Action::Destination),
            );

            if self.delay.is_some() {
                delay.paint_menu(
                    brush,
                    selected,
                    |index| state_for(Action::ChooseDelay(index)),
                    |index| DELAY_LABELS[index],
                );
            }
        }
    }
}
