use stilra_ui::{Rect, TextEdit};
use stilra_wlclient::{
    BUTTON_LEFT, BUTTON_RIGHT, KeyEvent, PointerEvent, Seat, SeatHandler,
    wayland_client::protocol::wl_surface::WlSurface,
};

use crate::folder_picker::{Choice, FolderPicker};

use super::{
    Command, Editor, Mode, Tool,
    annotations::Point,
    selection::{Selection, pixel_point},
    toolbar::{Action, COLORS, Toolbar},
};

impl SeatHandler for Editor {
    type Key = u32;

    fn seat(&mut self) -> &mut Seat<u32> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<u32> {
        self.displays.iter().find_map(|(id, _)| {
            self.displays
                .layer(id)
                .filter(|layer| layer.surface() == surface)
                .map(|_| id)
        })
    }

    fn pointer_event(&mut self, id: u32, event: PointerEvent) {
        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                self.motion(id, (x.floor() as i32, y.floor() as i32));
            }
            PointerEvent::Button {
                button,
                pressed,
                x,
                y,
            } => {
                let point = (x.floor() as i32, y.floor() as i32);

                match (button, pressed) {
                    (BUTTON_LEFT, true) => self.press(id, point),
                    (BUTTON_LEFT, false) => self.release(id, point),
                    (BUTTON_RIGHT, true)
                        if self
                            .toolbar(id)
                            .and_then(|toolbar| toolbar.hit(point))
                            .is_some_and(|(_, action)| action == Action::Save) =>
                    {
                        self.context = Some((id, point));
                    }

                    _ => {}
                }

                self.change();
            }
            PointerEvent::Leave => {
                self.pointer = None;
                self.change();
            }
            PointerEvent::Scroll { vertical } => {
                if let Some(picker) = &mut self.picker {
                    picker.scroll(vertical.signum() as i32);
                    self.change();
                }
            }
        }
    }

    fn key_event(&mut self, id: u32, event: KeyEvent) {
        self.handle_key(id, event);
    }
}

impl Editor {
    fn toolbar(&self, output: u32) -> Option<Toolbar> {
        self.bounds(output)
            .map(|bounds| Toolbar::new(bounds, self.active_crop(output)))
    }

    fn active_crop(&self, output: u32) -> Option<Rect> {
        self.selection
            .as_ref()
            .filter(|selection| selection.output == output && selection.confirmed)
            .and_then(|selection| selection.crop.rect())
    }

    fn motion(&mut self, id: u32, point: Point) {
        if self.pointer.replace((id, point)) == Some((id, point)) {
            return;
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

        self.change();
    }

    fn press(&mut self, id: u32, point: Point) {
        let Some(bounds) = self.bounds(id) else {
            return;
        };

        self.pointer = Some((id, point));

        if let Some((output, origin)) = self.context.take() {
            if output == id && context_menu(bounds, origin).contains(point.0, point.1) {
                self.action(Action::SaveAs);
            }

            return;
        }

        if let Some(picker) = &self.picker {
            match picker.click(bounds, point) {
                Some(Choice::Folder(path)) => self.choose_folder(path),
                Some(Choice::Confirm(path)) => self.pending = Some(Command::Save(path)),
                Some(Choice::Cancel) => self.picker = None,
                None => {}
            }

            return;
        }

        if self.typing.is_some() {
            return;
        }

        let toolbar = Toolbar::new(bounds, self.active_crop(id));
        self.focus = None;
        self.notice = None;

        if let Some((_, action)) = toolbar.hit(point) {
            self.action(action);
            return;
        }

        if toolbar.covers(point) {
            return;
        }

        if self.tool == Tool::Select && self.select_mark(id, point) {
            return;
        }

        if let Some(crop) = self.active_crop(id)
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

        if self.selection.is_none() && self.mode != Mode::Region {
            self.confirm(id, point);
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
            *selection = Selection::new(id, bounds);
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
        let selection = self.selection.as_mut().expect("active crop");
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
        if self.typing.is_some() {
            return;
        }

        let pixel = self.source_point(id, point);

        if let Some(selection) = self
            .selection
            .as_mut()
            .filter(|selection| selection.output == id)
        {
            if selection.crop.dragging() {
                selection.crop.motion(point.0, point.1);
                selection.crop.release();
                selection.confirmed = !selection.crop.too_small(1);
            }

            if selection.marks.active() {
                if let Some(pixel) = pixel {
                    selection.marks.motion(pixel);
                }

                selection.marks.finish(String::new());
            }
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

    fn confirm(&mut self, output: u32, point: Point) {
        let Some(bounds) = self.bounds(output) else {
            return;
        };

        match self.mode {
            Mode::Region => {}
            Mode::Output => {
                let mut selection = Selection::new(output, bounds);
                selection.crop.set(bounds);
                selection.confirmed = true;
                self.selection = Some(selection);
            }
            Mode::Window => {
                if let Some(name) = self
                    .displays
                    .outputs()
                    .get(output)
                    .map(|output| output.name())
                    && let Some(window) = self.topology.window(name, point)
                {
                    let mut selection = Selection::new(output, bounds);
                    selection.crop.set(window.area);

                    // Finish on the capture queue before dispatching more editor input.
                    match self.capture.window(&window.id) {
                        Ok(still) => {
                            selection.window = selection
                                .crop
                                .rect()
                                .map(|area| (area, window.border.surround(still)));
                            selection.confirmed = true;
                            self.selection = Some(selection);
                        }
                        Err(error) => self.action_failed("window", None, error.as_ref()),
                    }
                }
            }
        }
    }

    fn choose_folder(&mut self, path: std::path::PathBuf) {
        match FolderPicker::open(path.clone()) {
            Ok(picker) => self.picker = Some(picker),
            Err(error) => {
                stilra_log::warn!(
                    "action",
                    operation = "open-folder",
                    path = path,
                    errno = error.raw_os_error(),
                    "open folder failed: {error}"
                );
                self.notice = Some(format!("Open folder: {error}"));
            }
        }
    }
}

pub(super) fn context_menu(bounds: Rect, point: Point) -> Rect {
    Rect::new(
        point.0.min(bounds.right() - 115),
        point.1.min(bounds.bottom() - 36),
        115,
        36,
    )
}

mod actions;
