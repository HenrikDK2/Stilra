use stilra_ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, IconSegmented, ToolbarButton, Tooltip},
};

use super::{Action, MODE_ICONS, MODES, Style, Toolbar};

impl Toolbar {
    pub fn paint(&self, brush: &mut Brush, model: Style) {
        brush.popover(self.bar, 14, false);

        if let Some(popup) = self.popup {
            brush.popover(popup, 10, false);
            let label = Rect::new(popup.x + 8, popup.bottom() - 36, popup.width - 16, 28);
            brush.label(
                "Format · PNG",
                stilra_ui::text::Style::new(12, 550),
                label,
                brush.theme.text2,
            );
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
            let info = action.info(&model);
            let item = state(index, action);

            if item.hover && info.hint && !(self.context.is_some() && item.selected) {
                tooltip = Some((rect, info.label.clone()));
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
                        let button = Button::new(rect, &info.label).radius(
                            if self.popup.is_some_and(|area| area.contains(rect.x, rect.y)) {
                                8
                            } else {
                                14
                            },
                        );

                        let button = if action == Action::Capture {
                            button.primary()
                        } else {
                            button
                        };
                        button.paint(brush, item);
                    }
                }
            }
        }

        if let Some(context) = self.context {
            context.paint(brush, &model);
        }

        if let Some((rect, label)) = tooltip {
            Tooltip::new(&label).above(brush, rect, self.bounds);
        }
    }
}
