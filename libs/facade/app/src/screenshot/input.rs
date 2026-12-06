use stilra_ui::{
    IconKind, Rect, TextEdit,
    widgets::{Menu, PopupItem},
};

use stilra_wlclient::KeyEvent;

mod seat;

use crate::folder_picker::{Choice, FolderPicker};

use super::{
    Command, Editor, Mode, Tool,
    annotations::Point,
    selection::{Selection, pixel_point},
    toolbar::{Action, COLORS, Toolbar},
};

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

        if let Some((output, menu)) = self.context.take() {
            let mut view = Menu::default();
            view.hover_popup(menu, Some(point), 1, |_| SAVE_AS);

            if output == id && view.hovered_action().is_some() {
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

pub(super) const SAVE_AS: PopupItem<'static> =
    PopupItem::new("Save As…").symbol(IconKind::Download);

mod actions;
