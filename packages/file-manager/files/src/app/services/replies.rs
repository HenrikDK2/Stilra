use files_ops::{lanes::Reply, loader::Loaded};

use super::{App, Direction};

impl App {
    pub(super) fn reply(&mut self, reply: Reply) {
        match reply {
            Reply::Operation(job, notice) => self.operation_reply(job, notice),
            Reply::Started(Ok(child)) => self.instance.track(child),
            Reply::Started(Err(error)) => self.report(format!("Could not launch: {error}")),
            Reply::DefaultSaved(Ok(())) => self.trace.emit(format_args!("files-default-saved")),
            Reply::DefaultSaved(Err(error)) => {
                self.report(format!("Could not save default: {error}"))
            }
            Reply::Loaded {
                worker,
                token,
                result,
            } => {
                self.lanes.finished(worker);
                self.loaded(token, result);
            }
        }
    }

    fn loaded(&mut self, token: u64, result: Loaded) {
        match result {
            Loaded::FileAction(path, action) => self.file_action_reply(token, path, action),
            Loaded::Archiver(command, found) => self.archiver_reply(command, found),
            Loaded::BookmarkEdited(result) => self.bookmark_edited(result),
            Loaded::Applications(path, open, choices) => {
                self.choices_loaded(token, path, open, *choices)
            }
            Loaded::Properties(result) => self.properties_loaded(token, result),
            Loaded::Clipboard(result) => self.clipboard_reply(token, result),
            Loaded::Thumbnail(result) => self.thumbnail_reply(result),
            Loaded::ThumbnailsFlushed => self.thumbnails_flushed(),
            Loaded::TimeZone(Some(zone)) => {
                self.zone = zone;
                self.damage.add(self.layout.list.area());
            }
            Loaded::FileSymbols(symbols) => {
                self.window.shapes.add_file_symbols(symbols);

                if let Some(viewport) = &mut self.window.viewport {
                    viewport.invalidate();
                }

                self.invalidate();
                self.trace.emit(format_args!("files-symbols-ready"));
            }
            Loaded::TileSymbols(symbols) => {
                self.window.shapes.add_file_symbols(symbols);

                if self.settings.grid.active {
                    self.damage.add(self.layout.list.area());
                }

                self.trace.emit(format_args!("files-tile-symbols-ready"));
            }
            Loaded::Listed(result, watch) => self.listed(token, result, watch),
            Loaded::Completed(result) if token == self.navigation.generation => {
                self.path_completion(result)
            }
            Loaded::LinkTarget(path, directory) if token == self.navigation.generation => {
                if directory {
                    self.navigate(path, Direction::Visit);
                } else {
                    self.open_file(path);
                }
            }
            Loaded::Metadata(rows) if token == self.navigation.generation => {
                self.update_metadata(rows)
            }
            Loaded::Places(places, bookmarks, watched) => {
                self.services.places_pending = false;

                for watch in &self.sidebar.watched {
                    if Some(watch.id) != self.navigation.watch
                        && !watched.iter().any(|entry| entry.id == watch.id)
                    {
                        let _ = self.watch.remove(watch.id);
                    }
                }

                self.replace_places(places, bookmarks);
                self.sidebar.watched = watched;
                self.damage.add(self.layout.sidebar);

                if self.sidebar.edits.reload {
                    self.queue_places();
                }
            }
            Loaded::Devices(drives) => self.mounted_devices(drives),
            Loaded::BusyDevice(process) => self.device_busy(process),
            Loaded::Space(path, Some(space)) => {
                self.trace.emit(format_args!(
                    "files-free mount={} free={}",
                    path.display(),
                    space.available
                ));
                self.sidebar.spaces.insert(path, space);
                self.damage.add(self.layout.sidebar);
                self.damage.add(self.layout.footer);
            }
            _ => {}
        }
    }
}
