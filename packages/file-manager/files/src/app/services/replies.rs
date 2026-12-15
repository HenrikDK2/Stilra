use files_core::Kind;
use files_ops::{
    lanes::{Priority, Reply},
    loader::{Loaded, Task},
};

use stilra_app::ui::Text;
use stilra_config::Look;

use super::{App, DEVICES_TOKEN, Direction, Settings};

const TEXT_TOKEN: u64 = u64::MAX - 16;
const FILE_TYPES_TOKEN: u64 = u64::MAX - 17;

impl App {
    pub fn queue_space(&mut self) {
        for path in self.sidebar.drives.iter().flat_map(|drive| &drive.points) {
            self.lanes.load(
                DEVICES_TOKEN,
                self.mounts.device(path),
                Priority::Metadata,
                Task::Space(path.clone()),
            );
        }
    }

    /// Asks a worker to type the listed files' extensions and names that are
    /// not yet known, so painting only ever reads resolved icons.
    fn queue_file_types(&mut self) {
        let list = &mut self.list;
        let names = list
            .entries
            .all()
            .filter(|&id| list.entries.kind(id) == Some(Kind::File))
            .filter_map(|id| list.entries.name(id)?.to_str());

        for keys in list.types.unresolved(names) {
            self.lanes.load(
                FILE_TYPES_TOKEN,
                None,
                Priority::Visible,
                Task::FileTypes(keys),
            );
        }
    }

    pub(super) fn prepare_text(&mut self) {
        self.queue_text(self.settings.look.clone());
    }

    pub(super) fn update_text(&mut self, settings: &Settings) {
        let look = &settings.look;

        if self.settings.look.font != look.font || self.settings.look.mono != look.mono {
            self.queue_text(look.clone());
        }
    }

    fn queue_text(&mut self, look: Look) {
        self.lanes.cancel(TEXT_TOKEN);

        // The footer needs this separator even if the configured face lacks it.
        self.services.text_pending = self.lanes.load(
            TEXT_TOKEN,
            None,
            Priority::Visible,
            Task::PrepareText(
                look.font.clone(),
                look.mono.clone(),
                "·",
                super::super::paint::DEVICE_FOOTER_TEXT,
            ),
        );

        if !self.services.text_pending {
            self.text = Text::new(&look.font, &look.mono);
            self.details.widths = super::super::list::details_widths(&mut self.text);
            self.relayout();
        }
    }

    pub(super) fn reply(&mut self, reply: Reply) {
        match reply {
            Reply::Sharing(token, path, action, result) => {
                self.lanes.sharing_finished();
                self.sharing_reply(token, path, *action, *result);
            }
            Reply::SambaPassword(token, result) => {
                self.lanes.sharing_finished();
                self.samba_password_reply(token, result);
            }
            Reply::Property(token, reply) => self.property_reply(token, reply),
            Reply::FolderSize(bytes) => self.folder_sized(bytes),
            Reply::Video(result) => self.video_reply(result),
            Reply::Operation(job, notice) => self.operation_reply(job, notice),
            Reply::Started(Ok(())) => {}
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
                self.services.retry_devices(
                    &mut self.lanes,
                    &self.mounts,
                    &self.settings.hidden_mounts,
                );
                self.loaded(token, result);
            }
        }
    }

    fn loaded(&mut self, token: u64, result: Loaded) {
        match result {
            Loaded::NetworkList(location, result) => self.network_listed(token, location, result),
            Loaded::FileAction(path, action) => self.file_action_reply(token, path, action),
            Loaded::Archiver(command, found) => self.archiver_reply(command, found),
            Loaded::BookmarkEdited(result) => self.bookmark_edited(result),
            Loaded::Applications(path, open, choices) => {
                self.choices_loaded(token, path, open, *choices)
            }
            Loaded::Clipboard(result) => self.clipboard_reply(token, result),
            Loaded::Thumbnail(result) => self.thumbnail_reply(result),
            Loaded::ThumbnailsFlushed => self.thumbnails_flushed(),
            Loaded::TimeZone(Some(zone)) => {
                self.zone = zone;
                self.damage.add(self.layout.list.area());
            }
            Loaded::PreparedText(font, mono, text)
                if self.settings.look.font == font && self.settings.look.mono == mono =>
            {
                self.services.text_pending = false;
                self.text = *text;
                self.details.widths = super::super::list::details_widths(&mut self.text);
                self.relayout();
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
            Loaded::FileTypes(types) => {
                for art in self.list.types.resolved(types) {
                    self.window.shapes.add_file_art(art);
                }

                self.damage.add(self.layout.list.area());
            }
            Loaded::Listed(result, watch) => {
                self.listed(token, result, watch);
                self.queue_file_types();
            }
            Loaded::PathExpanded(path, query) if token == self.navigation.generation => {
                self.path_expanded(path, query)
            }
            Loaded::Completed(result, query) if token == self.navigation.generation => {
                self.path_completion(result, query)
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
            Loaded::Places(places, bookmarks, saved, watched) => {
                self.services.places_pending = false;

                for watch in &self.sidebar.watched {
                    if Some(watch.id) != self.navigation.watch
                        && !watched.iter().any(|entry| entry.id == watch.id)
                    {
                        let _ = self.watch.remove(watch.id);
                    }
                }

                self.replace_places(places, bookmarks, saved);
                self.sidebar.watched = watched;
                self.damage.add(self.layout.sidebar);

                if self.sidebar.edits.reload {
                    self.queue_places();
                }
            }
            Loaded::Devices(drives, local) => self.mounted_devices(drives, local),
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
