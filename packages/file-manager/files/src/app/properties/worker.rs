use std::sync::Arc;

use files_ops::{
    lanes::{PropertyReply, PropertyTask},
    properties::Edited,
};

use stilra_sys::inotify::DirectoryEvent;

use super::{App, PopupMenu, filename};
use stilra_app::ui::TextEdit;

impl App {
    pub(in super::super) fn properties_affected(&self, event: &DirectoryEvent<'_>) -> bool {
        self.properties.as_ref().is_some_and(|dialog| {
            event.overflow()
                || (event.watch == self.navigation.watch
                    && dialog.state.paths.iter().any(|path| {
                        path.parent() == Some(self.current()) && path.file_name() == event.name
                    }))
        })
    }

    pub(in super::super) fn watch_properties(
        &self,
        runtime: &mut stilra_app::Runtime<'_, Self>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(properties) = self.property_watch.clone() {
            runtime.on_readable(properties, |app, watch| {
                if watch.changed()? {
                    app.refresh_properties();
                }

                Ok(true)
            })?;
        }

        Ok(())
    }

    pub(in super::super) fn refresh_properties(&mut self) {
        let Some(dialog) = self.properties.as_mut() else {
            return;
        };

        let state = &mut dialog.state;

        if state.work.scanning || state.work.editing {
            state.work.refresh_pending = true;
            return;
        }

        state.token = PopupMenu::next_token();
        state.stop = Arc::default();
        state.work.scanning = self.lanes.property(
            state.token,
            PropertyTask::Read(
                state.paths.clone(),
                self.settings.grid.limits,
                state.stop.clone(),
            ),
        );

        if !state.work.scanning {
            state.error = Some("Properties worker is busy".into());
        }

        dialog.invalidate();
    }

    pub(in super::super) fn property_reply(&mut self, token: u64, reply: PropertyReply) {
        let Some(dialog) = self
            .properties
            .as_mut()
            .filter(|dialog| dialog.state.token == token)
        else {
            return;
        };

        let state = &mut dialog.state;
        let mut refresh = false;

        match reply {
            PropertyReply::Read(Ok(data)) => {
                state.data = Some(data);
                state.normalize_tab();
                state.work.scanning = self.lanes.property(
                    token,
                    PropertyTask::Scan(
                        state.paths.clone(),
                        state.stop.clone(),
                        self.property_watch.clone(),
                    ),
                );

                if !state.work.scanning {
                    state.error = Some("Properties worker is busy".into());
                }
            }
            PropertyReply::Read(Err(error)) => {
                state.work.scanning = false;
                state.error = Some(format!("Could not read properties: {error}"));
            }
            PropertyReply::Progress(usage) => state.usage = usage,
            PropertyReply::Scanned(usage, lease) => {
                state.work.scanning = false;
                state.usage = usage;
                state.lease = lease;
                self.trace.emit(format_args!(
                    "files-properties bytes={} files={} folders={} stopped={}",
                    usage.bytes, usage.files, usage.folders, usage.stopped
                ));
                refresh = std::mem::take(&mut state.work.refresh_pending) && !usage.stopped;
            }
            PropertyReply::Edited(result) => {
                state.work.editing = false;
                let checksum = state.checksum_pending.take();

                match result {
                    Ok(Edited::Renamed(path)) => {
                        state.name = TextEdit::new(filename(&path), 0);
                        state.editing_name = false;
                        state.paths = vec![path];
                        dialog.role.toplevel().set_title(state.title());
                        self.trace.emit(format_args!("files-properties-renamed"));
                        refresh = true;
                    }
                    Ok(Edited::Default) => {
                        self.trace.emit(format_args!("files-default-saved"));
                        refresh = true;
                    }
                    Ok(Edited::Permissions) => {
                        state.changed_mask = 0;
                        self.trace
                            .emit(format_args!("files-properties-permissions-saved"));
                        refresh = true;
                    }
                    Ok(Edited::Ownership) => {
                        self.trace
                            .emit(format_args!("files-properties-ownership-saved"));
                        refresh = true;
                    }
                    Ok(Edited::Checksum(value)) => {
                        if let Some(index) = checksum {
                            state.checksums[index] = Some(value);
                            self.trace
                                .emit(format_args!("files-properties-checksum-saved"));
                        }
                    }
                    Err(error) => {
                        if !state.editing_name {
                            state.name = TextEdit::new(filename(&state.paths[0]), 0);
                        }

                        state.error = Some(error.to_string());
                    }
                }

                refresh |= std::mem::take(&mut state.work.refresh_pending);
            }
        }

        dialog.invalidate();

        if refresh {
            self.refresh_properties();
        }
    }
}
