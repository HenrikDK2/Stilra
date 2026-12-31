pub(super) use files_ops_ui::ActiveDrag;
use stilra_app::{
    ui::Widgets,
    wl::{BUTTON_LEFT, Error, PointerEvent},
};

use super::*;

pub(in crate::app) trait DragImpl {
    fn end_drag_on_pointer(&mut self, event: &PointerEvent);
    fn file_drag_pointer(&mut self, event: PointerEvent) -> bool;
    fn start_file_drag(&mut self, press: Press) -> bool;
    fn cancel_file_drag(&mut self) -> bool;
    fn drag_escaped(&self) -> bool;
    fn paint_drag(&mut self) -> Result<(), Error>;
}

impl DragImpl for files_app_state::App<App> {
    /// Pointer motion or buttons reach the source window only once its drag is over.
    fn end_drag_on_pointer(&mut self, event: &PointerEvent) {
        if matches!(
            event,
            PointerEvent::Button { .. } | PointerEvent::Move { .. }
        ) && let Some(drag) = self
            .wayland_clipboard
            .as_mut()
            .and_then(|c| c.drag.as_mut())
        {
            drag.dropped = true;
        }
    }

    fn file_drag_pointer(&mut self, event: PointerEvent) -> bool {
        self.end_drag_on_pointer(&event);

        let Some(clipboard) = &mut self.wayland_clipboard else {
            return false;
        };

        let press = match event {
            PointerEvent::Button {
                pressed,
                button: BUTTON_LEFT,
                x,
                y,
            } => {
                let at = (x as i32, y as i32);

                if !pressed {
                    if let Some(press) = clipboard.press.take()
                        && let Some(row) = press.release_row(
                            self.navigation.generation,
                            self.list.hit(self.layout, at.0, at.1),
                            &self.list.entries,
                        )
                    {
                        self.primary_click(at, Some(row));
                        return true;
                    }

                    return false;
                }

                let click_on_release = !self.input.mods.ctrl() && !self.input.mods.shift();
                clipboard.press = self
                    .list
                    .hit(self.layout, at.0, at.1)
                    .filter(|_| self.menu.is_none() && !self.ops.overlays_list())
                    .and_then(|row| self.list.entries.visible().get(row).copied())
                    .map(|entry| Press {
                        at,
                        entry,
                        serial: self.seat.serial(),
                        generation: self.navigation.generation,
                        click_on_release,
                    });
                return click_on_release && clipboard.press.is_some();
            }
            PointerEvent::Move { x, y }
                if clipboard.press.as_ref().is_some_and(|press| {
                    press
                        .at
                        .0
                        .abs_diff(x as i32)
                        .max(press.at.1.abs_diff(y as i32))
                        >= 5
                }) =>
            {
                clipboard.press.take()
            }

            PointerEvent::Leave => {
                clipboard.press = None;
                return false;
            }
            _ => return false,
        };

        press.is_some_and(|press| self.start_file_drag(press))
    }

    fn start_file_drag(&mut self, press: Press) -> bool {
        let Some(row) = press.drag_row(self.navigation.generation, &self.list.entries) else {
            return false;
        };
        let Some((path, kind)) = self.row_path(row) else {
            return false;
        };

        self.release_item_click();
        let preview = self.list.preview(press.entry, Some(&self.thumbnails));

        let mut paths = self.selected_paths();

        if !paths.contains(&path) {
            paths = vec![path];
        }

        let folder = (kind.is_directory() && paths.len() == 1).then(|| paths[0].clone());
        let device = self.mounts.shared_device(&paths);

        let icon = DragIcon::from_preview(&self.window.shell, preview, paths.len());
        let Some(clipboard) = self.wayland_clipboard.as_mut() else {
            return false;
        };

        let source = make_source(clipboard, &self.window.shell.queue, &paths, false);
        source.set_actions(ACTIONS | DndAction::Ask);
        clipboard.device.start_drag(
            Some(&source),
            self.window.role.surface(),
            Some(icon.surface()),
            press.serial,
        );

        if let Some(previous) = clipboard.drag.replace(ActiveDrag {
            source,
            paths,
            folder,
            device,
            icon,
            action: DndAction::empty(),
            accepted: false,
            escaped: false,
            dropped: false,
        }) {
            previous.source.destroy();
        }

        true
    }

    /// Escape during a drag out of the list: every target stops accepting, so the
    /// gap closes and releasing drops nowhere; the compositor then cancels the drag.
    fn cancel_file_drag(&mut self) -> bool {
        let Some(drag) = self
            .wayland_clipboard
            .as_mut()
            .and_then(|clipboard| clipboard.drag.as_mut())
            .filter(|drag| !drag.escaped && !drag.dropped)
        else {
            return false;
        };

        drag.escaped = true;
        self.update_drop_action();

        true
    }

    fn drag_escaped(&self) -> bool {
        self.wayland_clipboard
            .as_ref()
            .and_then(|clipboard| clipboard.drag.as_ref())
            .is_some_and(|drag| drag.escaped)
    }

    fn paint_drag(&mut self) -> Result<(), Error> {
        let Some(drag) = self
            .wayland_clipboard
            .as_mut()
            .and_then(|clipboard| clipboard.drag.as_mut())
        else {
            return Ok(());
        };

        let action = if drag.accepted {
            match drag.action {
                DndAction::Copy => "Copy",
                DndAction::Move => "Move",
                DndAction::Ask if self.input.mods.ctrl() && self.input.mods.shift() => "Link",
                DndAction::Ask => "Choose…",
                _ => "",
            }
        } else {
            ""
        };

        drag.icon.paint(
            &self.window.shell,
            Widgets::new(
                &mut self.text,
                &self.settings.look.theme,
                &mut self.window.shapes,
            ),
            action,
        )
    }
}
