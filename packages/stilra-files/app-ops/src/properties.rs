use std::path::PathBuf;

use files_ops::lanes::{PropertyReply, PropertyTask};
pub(super) use files_properties::{Action, Dialog, Watch};
use stilra_app::{
    Size,
    wl::{self, Error, KeyEvent, PointerEvent},
};
use stilra_sys::inotify::DirectoryEvent;

use files_app_state::{App, Host, next_token, window::Role};
use files_navigation::Direction;

pub trait PropertiesImpl {
    fn show_properties(&mut self, path: PathBuf);
    fn show_context_properties(&mut self, path: PathBuf);
    fn show_device_properties(&mut self, path: PathBuf);
    fn show_selection_properties(&mut self, paths: Vec<PathBuf>);
    fn configure_properties(&mut self, id: u64, size: Size);
    fn damage_properties(&mut self, id: u64);
    fn close_properties(&mut self, id: u64);
    fn paint_properties(&mut self) -> Result<(), Error>;
    fn properties_pointer(&mut self, id: u64, event: PointerEvent);
    fn blur_properties(&mut self, id: u64);
    fn properties_key(&mut self, id: u64, event: KeyEvent);
    fn properties_affected(&self, event: &DirectoryEvent<'_>) -> bool;
    fn refresh_properties(&mut self);
    fn property_reply(&mut self, token: u64, reply: PropertyReply);
    fn property_action(&mut self, id: u64, action: Option<Action>);
}

impl<D: Host> PropertiesImpl for App<D> {
    fn show_properties(&mut self, path: PathBuf) {
        self.show_selection_properties(vec![path]);
    }

    fn show_context_properties(&mut self, path: PathBuf) {
        let selected = self.selected_paths();

        if selected.contains(&path) {
            self.show_selection_properties(selected);
        } else {
            self.show_properties(path);
        }
    }

    fn show_device_properties(&mut self, path: PathBuf) {
        self.show_properties(path);

        if let Some(dialog) = &mut self.properties {
            dialog.set_tab(3);
        }
    }

    fn show_selection_properties(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty()
            || self
                .properties
                .as_ref()
                .is_some_and(|dialog| dialog.paths() == paths.as_slice())
        {
            return;
        }

        self.menu = None;
        let id = next_token();
        let title = Dialog::title_for(&paths);
        let builder = wl::Window::builder()
            .parent(&self.window.role)
            .app_id("files")
            .title(&title)
            .min_size(Size::new(460, 220));
        let (role, scale) = self.create_window(builder, Role::Properties(id));
        self.properties = Some(Dialog::new(id, role, scale, paths));
        self.refresh_properties();
    }

    fn configure_properties(&mut self, id: u64, size: Size) {
        if let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) {
            dialog.configure(size);
        }
    }

    fn damage_properties(&mut self, id: u64) {
        if let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) {
            dialog.invalidate();
        }
    }

    fn close_properties(&mut self, id: u64) {
        if self
            .properties
            .as_ref()
            .is_some_and(|dialog| dialog.id == id)
        {
            self.properties = None;
            if let Err(error) = self.property_watch.command(Watch::close) {
                stilra_log::warn!("app", "files: Could not detach properties watch: {error}");
            }
        }
    }

    fn paint_properties(&mut self) -> Result<(), Error> {
        let Some(dialog) = self.properties.as_mut() else {
            return Ok(());
        };

        let focused = self.seat.keyboard_focus() == Some(Role::Properties(dialog.id));
        let animate = self.settings.animations == files_view::theme::Animations::On;
        let painted = dialog.paint(
            &mut self.text,
            &self.settings.look.theme,
            &mut self.window.shapes,
            &self.window.shell.shm,
            &self.window.shell.queue,
            &self.window.frost,
            &self.zone,
            self.settings.translucent,
            animate,
            focused,
        )?;

        if let Some((tab, height)) = painted {
            self.trace.emit(format_args!(
                "files-properties-frame tab={tab} height={height}"
            ));
        }

        Ok(())
    }

    fn properties_pointer(&mut self, id: u64, event: PointerEvent) {
        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) else {
            return;
        };

        let animate = self.settings.animations == files_view::theme::Animations::On;
        let outcome = dialog.pointer_event(&mut self.text, animate, event);
        if let Some(shape) = outcome.cursor {
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                shape,
            );
        }

        self.property_action(id, outcome.action);
    }

    fn blur_properties(&mut self, id: u64) {
        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) else {
            return;
        };

        let action = dialog.blur();
        self.property_action(id, action);
    }

    fn properties_key(&mut self, id: u64, event: KeyEvent) {
        if self.text_clipboard_key(event) {
            return;
        }

        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) else {
            return;
        };

        let action = dialog.key_event(event);
        self.property_action(id, action);
    }

    fn property_action(&mut self, id: u64, mut action: Option<Action>) {
        if let Some(Action::Calculate(index)) = action
            && let Some(dialog) = self.properties.as_mut()
        {
            action = Some(Action::Edit(dialog.resolve_calculate(index)));
        }

        match action {
            Some(Action::Close) => self.close_properties(id),
            Some(Action::Move) => {
                if let (Some(dialog), Some(seat)) = (&self.properties, self.seat.wl_seat()) {
                    dialog.role.toplevel()._move(seat, self.seat.serial());
                }
            }
            Some(Action::Containing(path)) => {
                self.navigate(path, Direction::Visit);
            }
            Some(Action::Edit(edit)) => {
                let Some(dialog) = self.properties.as_mut() else {
                    return;
                };

                let token = dialog.begin_edit();
                let own_stop = edit.stop_flag();
                let accepted = self.lanes.property(token, PropertyTask::Edit(edit));
                dialog.finish_edit_submit(accepted, own_stop);
            }
            Some(Action::Copy(field)) => {
                if let Some(value) = self
                    .properties
                    .as_ref()
                    .and_then(|dialog| dialog.copy_value(field))
                {
                    let success = self.copy_clipboard_text(&value);
                    if let Some(dialog) = &mut self.properties {
                        dialog.set_copy_status(field, success, stilra_sys::time::monotonic_ns());
                    }
                }
            }
            Some(Action::Calculate(_)) | None => {}
        }
    }

    fn properties_affected(&self, event: &DirectoryEvent<'_>) -> bool {
        self.properties.as_ref().is_some_and(|dialog| {
            event.overflow()
                || (event.watch == self.navigation.watch
                    && dialog.paths().iter().any(|path| {
                        path.parent() == Some(self.current())
                            && (path.file_name() == event.name
                                || event
                                    .name
                                    .and_then(crate::app::grid::companion_program)
                                    .is_some_and(|name| path.file_name() == Some(name)))
                    }))
        })
    }

    fn refresh_properties(&mut self) {
        let Some(dialog) = self.properties.as_mut() else {
            return;
        };

        let Some(req) = dialog.prepare_refresh(crate::app::next_token()) else {
            return;
        };

        let accepted = self.lanes.property(
            req.token,
            PropertyTask::Read(req.paths, self.settings.grid.limits, req.stop),
        );
        dialog.finish_refresh_submit(accepted);
    }

    fn property_reply(&mut self, token: u64, reply: PropertyReply) {
        let Some(dialog) = self.properties.as_mut() else {
            return;
        };

        let Some(outcome) = dialog.apply_reply(token, reply) else {
            return;
        };

        if let Some(trace) = outcome.trace {
            self.trace.emit(format_args!("{trace}"));
        }

        if let Some((scan_token, paths, stop)) = outcome.start_scan {
            let watch = self.property_watch.command(Watch::open);
            if let Err(error) = &watch {
                stilra_log::warn!("app", "files: Could not attach properties watch: {error}");
            }

            let accepted = self
                .lanes
                .property(scan_token, PropertyTask::Scan(paths, stop, watch.ok()));
            if let Some(dialog) = self.properties.as_mut() {
                dialog.finish_scan_submit(accepted);
            }
        }

        if outcome.refresh {
            self.refresh_properties();
        }
    }
}
