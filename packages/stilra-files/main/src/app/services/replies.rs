use files_core::Kind;
use files_ops::{
    lanes::{Priority, Reply},
    loader::{Loaded, Task},
};

use stilra_app::ui::Text;
use stilra_config::Look;

use super::{App, DEVICES_TOKEN, Direction, Settings};

const TEXT_TOKEN: u64 = u64::MAX - 16;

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
    pub(in crate::app) fn queue_file_types(&mut self) {
        let list = &mut self.list;
        let names = list
            .entries
            .all()
            .filter(|&id| list.entries.kind(id) == Some(Kind::File))
            .filter_map(|id| list.entries.name(id).map(|name| name.to_string_lossy()));

        let batches = list.types.unresolved(names);

        for (index, keys) in batches.into_iter().enumerate() {
            self.load_file_types(keys, index == 0);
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
        // Launch and default-app work share the operation lane. Their completion
        // frees a slot for a previously accepted job that encountered backpressure.
        if !self.window.closed && matches!(&reply, Reply::Started(_) | Reply::DefaultSaved(_)) {
            self.start_operation();
        }
        match reply {
            Reply::Search(Some(update)) => self.search_update(update),
            Reply::Search(None) => {}
            Reply::Sharing(token, path, action, result) => {
                self.lanes.sharing_finished();
                self.sharing_reply(token, path, *action, *result);
            }
            Reply::Property(token, reply) => self.property_reply(token, reply),
            Reply::FolderSizes(replies) => {
                for reply in replies {
                    self.folder_sized(reply);
                }
            }
            Reply::Video(result) => self.video_reply(result),
            Reply::Tile(slot, token, result) => self.thumbnail_reply(slot, token, result),
            Reply::Icons(loaded) => self.loaded(0, loaded),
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
                if !self.window.closed {
                    self.write_bookmark();
                }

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
            Loaded::SaveChecked(path, result) => self.save_checked(token, path, result),
            Loaded::PickerChecked(result) => self.picker_checked(token, result),
            Loaded::DeletePrepared(id, result) => self.delete_prepared(token, id, result),
            Loaded::FileAction(path, action) => self.file_action_reply(token, path, action),
            Loaded::Archiver(command, found) => self.archiver_reply(command, found),
            Loaded::BookmarkEdited(result) => self.bookmark_edited(result),
            Loaded::Applications(path, open, choices) => {
                self.choices_loaded(token, path, open, *choices)
            }
            Loaded::Clipboard(result) => self.clipboard_reply(token, result),
            Loaded::Thumbnail(token, result) => self.thumbnail_reply(0, token, result),
            Loaded::ThumbnailsFlushed(result) => self.thumbnails_flushed(result),
            Loaded::SizeCacheLoaded(loaded) => self.size_cache_loaded(loaded),
            Loaded::SizeCacheSaved(result) => self.size_cache_saved(result),
            Loaded::TimeZone(Some(zone)) => {
                self.zone = zone;
                self.damage.add(self.layout.list.area());
            }
            Loaded::PreparedText(font, mono, text)
                if self.settings.look.font == font && self.settings.look.mono == mono =>
            {
                stilra_app::profiling::phase("startup:text-ready");
                self.services.text_pending = false;
                self.text = *text;
                self.details.widths = super::super::list::details_widths(&mut self.text);
                self.relayout();
            }

            icons @ (Loaded::FileSymbols(_) | Loaded::TileSymbols(_) | Loaded::FileTypes(..)) => {
                self.icons_loaded(icons)
            }
            Loaded::Listed(result, watch, metadata_complete) => {
                stilra_app::profiling::phase("startup:listed");
                self.listed(token, result, watch, metadata_complete);
            }
            Loaded::PathExpanded(path, query) if token == self.navigation.generation => {
                self.path_expanded(path, query)
            }
            Loaded::Completed(result, query) if token == self.navigation.generation => {
                self.path_completion(result, query)
            }
            Loaded::LinkTarget(path, directory) if token == self.row_generation() => {
                if directory {
                    self.navigate(path, Direction::Visit);
                } else {
                    self.open_file(path);
                }
            }
            Loaded::Metadata(rows) => self.update_metadata(token, rows),
            Loaded::Places(places, bookmarks, saved, watched) => {
                stilra_app::profiling::phase("startup:places-ready");
                self.services.places_pending = false;

                self.navigation
                    .retired
                    .extend(self.sidebar.watched.iter().map(|watch| watch.id));
                self.replace_places(places, bookmarks, saved);
                self.sidebar.watched = watched;
                self.release_directory_watches();
                self.damage.add(self.layout.sidebar);

                if self.sidebar.edits.reload {
                    self.queue_places();
                }
            }
            Loaded::Devices(drives, local, ended) => {
                self.mounted_devices(drives, local);
                if let Some(ended) = ended {
                    self.report(ended);
                }
            }
            Loaded::BusyDevice(process) => self.device_busy(process),
            Loaded::Space(path, Some(space)) => {
                self.trace.emit(format_args!(
                    "files-free mount={} free={}",
                    path.display(),
                    space.available
                ));

                // Every focus change asks again, usually for the same answer.
                if self.sidebar.spaces.insert(path, space) != Some(space) {
                    self.damage.add(self.layout.sidebar);
                    self.damage.add(self.layout.footer);
                }
            }
            Loaded::SourcesMeasured(request, size) => self.compress_measured(request, size),
            _ => {}
        }
    }
}
