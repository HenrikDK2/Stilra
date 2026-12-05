use stilra_app::wl::{BUTTON_LEFT, PointerEvent};

use super::*;

impl App {
    pub(in crate::app) fn file_drag_pointer(&mut self, event: PointerEvent) -> bool {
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
                let entries = &self.list.entries;
                clipboard.press = self
                    .list
                    .hit(self.layout, at.0, at.1)
                    .filter(|_| pressed && self.menu.is_none() && !self.ops.overlays_list())
                    .and_then(|row| {
                        entries.kind(entries.visible()[row]).map(|kind| Press {
                            at,
                            row,
                            serial: self.seat.serial(),
                            generation: self.navigation.generation,
                            folder: kind.is_directory(),
                        })
                    });
                return false;
            }
            PointerEvent::Move { x, y }
                if clipboard.press.as_ref().is_some_and(|press| {
                    !press.folder
                        && press
                            .at
                            .0
                            .abs_diff(x as i32)
                            .max(press.at.1.abs_diff(y as i32))
                            >= 5
                }) =>
            {
                clipboard.press.take()
            }

            PointerEvent::Leave => clipboard.press.take(),
            _ => return false,
        };

        let Some(press) = press.filter(|press| press.generation == self.navigation.generation)
        else {
            return false;
        };
        let Some((path, _)) = self.row_path(press.row) else {
            return false;
        };

        let mut paths = self.selected_paths();

        if !paths.contains(&path) {
            paths = vec![path];
        }

        let drag_device = self.mounts.device(self.current());
        let clipboard = self.wayland_clipboard.as_mut().unwrap();
        let source = clipboard.source(&self.window.shell.queue, &paths, false);
        source.set_actions(ACTIONS);
        clipboard.device.start_drag(
            Some(&source),
            self.window.role.surface(),
            None,
            press.serial,
        );

        if let Some(previous) = clipboard.drag.replace(source) {
            previous.destroy();
        }

        clipboard.drag_device = drag_device;

        // Let the normal leave handler clear hover and bookmark state.
        !matches!(event, PointerEvent::Leave)
    }
}
