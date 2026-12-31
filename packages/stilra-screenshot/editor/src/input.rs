use stilra_ui::{
    IconKind, Rect, TextEdit,
    widgets::{Menu, PopupItem},
};

use stilra_wlclient::KeyEvent;

mod seat;

use screenshot_annotations::{
    Point, Selection,
    selection::{pixel_point, restart, restore},
};

use super::{
    Command, Editor, Mode, Tool,
    toolbar::{Action, COLORS, OptionsMenu, Toolbar},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Hit {
    Toolbar(Action),
    SaveAsMenu,
}

#[derive(Default)]
pub(super) enum PressRoute {
    #[default]
    Canvas,
    Control,
}

impl Editor {
    fn context_hit(&self, id: u32, point: Point) -> bool {
        self.context.is_some_and(|(output, area)| {
            let mut menu = Menu::default();
            menu.hover_popup(area, Some(point), 1, |_| SAVE_AS);
            output == id && menu.hovered_action().is_some()
        })
    }

    fn action_enabled(&self, id: u32, action: Action) -> bool {
        let history = self
            .selection
            .as_ref()
            .filter(|selection| selection.output == id)
            .map_or_else(Default::default, |selection| selection.marks.available());
        action.enabled(self.controls_on(id), history)
    }

    fn toolbar(&self, output: u32) -> Option<Toolbar> {
        self.bounds(output).map(|bounds| {
            let controls = self.controls_on(output);
            Toolbar::new(bounds, controls, self.style_tool(output), self.mode_widths)
        })
    }

    fn active_crop(&self, output: u32) -> Option<Rect> {
        self.selection
            .as_ref()
            .filter(|selection| selection.output == output && selection.confirmed)
            .and_then(|selection| selection.crop.rect())
    }

    fn motion(&mut self, id: u32, point: Point) {
        let previous = self.pointer.replace((id, point));
        if previous == Some((id, point)) {
            return;
        }

        let prev_target = self.target.map(|(old, _)| old);
        if !self.controls.editing()
            && self.bounds(id).is_some_and(|bounds| {
                !Toolbar::may_hit(bounds, self.controls, self.mode_widths, point)
            })
        {
            self.target = Some((id, point));
        }

        if self.typing.is_none() {
            let pixel = self.source_point(id, point);

            if let Some(selection) = self
                .selection
                .as_mut()
                .filter(|selection| selection.output == id)
            {
                selection.crop.motion(point.0, point.1);

                if let Some(pixel) = pixel {
                    selection.marks.motion(pixel);
                }
            }
        }

        if let Some((old_id, _)) = previous
            && old_id != id
        {
            self.change_output(old_id);
        }
        if let Some(old_id) = prev_target
            && old_id != id
        {
            self.change_output(old_id);
        }
        self.change_output(id);
    }

    fn press(&mut self, id: u32, point: Point) {
        let Some(bounds) = self.bounds(id) else {
            return;
        };

        self.pointer = Some((id, point));
        let target = self.action_target(id, point);
        self.press_route = if target.is_some() {
            PressRoute::Control
        } else {
            PressRoute::Canvas
        };
        self.pointer_feedback.press(target);

        if self.context.is_some() {
            if target.is_none() {
                self.context = None;
            }

            return;
        }

        if self.typing.is_some() {
            return;
        }

        let Some(toolbar) = self.toolbar(id) else {
            return;
        };
        self.focus = None;
        self.notice = None;

        if toolbar.hit(point).is_some() || toolbar.covers(point) {
            return;
        }

        self.controls.options = OptionsMenu::Closed;
        self.controls.style = false;

        if self.controls.editing() && self.tool == Tool::Select && !self.controls.cropping() {
            if self.mode == Mode::Region
                && let Some(selection) = &mut self.selection
                && selection.output == id
                && selection.crop.resize_hit(point.0, point.1)
            {
                selection.crop.press(point.0, point.1);
                return;
            }

            if self.select_mark(id, point) {
                self.controls.style = true;
            }

            return;
        }

        if self.controls.editing()
            && let Some(crop) = self.active_crop(id)
            && crop.contains(point.0, point.1)
            && self.tool != Tool::Select
            && let Some(pixel) = self.source_point(id, point)
            && let Some(selection) = &mut self.selection
        {
            let width = if matches!(self.tool, Tool::Blur | Tool::Pixelate) {
                self.width * 4
            } else {
                self.width
            };
            selection.marks.begin(self.tool, pixel, self.color, width);

            if self.tool == Tool::Text {
                self.typing = Some(TextEdit::new(String::new(), 0));
            }

            return;
        }

        if self.controls.editing() && !self.controls.cropping() {
            return;
        }

        if !self.controls.editing() && self.mode != Mode::Region {
            self.target = Some((id, point));
            self.start_capture();
            return;
        }

        let selection = self
            .selection
            .get_or_insert_with(|| Selection::new(id, bounds));

        if selection.output != id
            || selection
                .crop
                .rect()
                .is_some_and(|crop| !crop.inset(-9).contains(point.0, point.1))
        {
            let bounds = if let Some((area, _)) = &selection.window {
                if selection.output != id || !area.contains(point.0, point.1) {
                    return;
                }
                *area
            } else {
                bounds
            };

            let previous = restart(selection, id, bounds);
            if previous.confirmed {
                self.previous_crop = Some((previous, self.mode));
            }
        }

        self.mode = Mode::Region;
        self.tool = Tool::Select;
        selection.crop.press(point.0, point.1);
    }

    fn select_mark(&mut self, id: u32, point: Point) -> bool {
        let Some(crop) = self.active_crop(id) else {
            return false;
        };

        let pixel = self.source_point(id, point);
        let Some(selection) = self.selection.as_mut() else {
            return false;
        };
        let style = pixel
            .filter(|_| crop.inset(9).contains(point.0, point.1))
            .and_then(|pixel| selection.marks.select(pixel));

        if let Some((tool, color, width)) = style {
            self.color = color;
            self.width = if tool.effect() { width / 4 } else { width };
            true
        } else {
            selection.marks.clear_selection();
            false
        }
    }

    fn release(&mut self, id: u32, point: Point) {
        self.pointer = Some((id, point));
        let press = self.pointer_feedback.take_press();

        if matches!(std::mem::take(&mut self.press_route), PressRoute::Control) {
            if let Some(press) = press
                && self.action_target(id, point) == Some(press)
            {
                match press.1 {
                    Hit::Toolbar(action) => self.action(action),
                    Hit::SaveAsMenu => {
                        self.context = None;
                        self.action(Action::SaveAs);
                    }
                }
            }

            return;
        }

        if self.typing.is_some() {
            return;
        }

        let pixel = self.source_point(id, point);
        let mut capture = false;

        if let Some(selection) = self
            .selection
            .as_mut()
            .filter(|selection| selection.output == id)
        {
            if selection.crop.dragging() {
                selection.crop.motion(point.0, point.1);
                selection.crop.release();
                selection.confirmed = !selection.crop.too_small(1);

                capture = selection.confirmed && !self.controls.editing();
            }

            if selection.marks.active() {
                if let Some(pixel) = pixel {
                    selection.marks.motion(pixel);
                }

                selection.marks.finish(String::new());
            }
        }

        if self.previous_crop.is_some() && self.controls.cropping() {
            if self.selection.as_ref().is_some_and(|s| s.confirmed) {
                self.previous_crop = None;
            } else {
                self.cancel_crop();
            }
        }

        if capture {
            self.start_capture();
        }
    }

    fn cancel_crop(&mut self) {
        if let Some((previous, mode)) = self.previous_crop.take() {
            if self.controls.cropping()
                && let Some(current) = &mut self.selection
            {
                restore(current, previous);
            } else {
                self.selection = Some(previous);
            }

            self.focus = None;
            self.mode = mode;
            self.controls.stage = crate::toolbar::Stage::Annotation;
        }
    }
    fn source_point(&mut self, id: u32, point: Point) -> Option<Point> {
        let bounds = self.bounds(id)?;
        let output = self.displays.outputs().get(id)?.name();
        let frame = self.frames.get(output)?;
        let selection = self
            .selection
            .as_ref()
            .filter(|selection| selection.output == id)?;
        let (area, frame) = selection.source(bounds, frame);

        Some(pixel_point(point, area, frame))
    }
}

pub(super) const SAVE_AS: PopupItem<'static> = PopupItem::new("Save As").symbol(IconKind::Download);

mod actions;
