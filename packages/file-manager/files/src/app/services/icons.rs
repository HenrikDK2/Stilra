//! Theme artwork for the first view loads beside the listing, and the first frame
//! waits for it so it never shows built-in glyphs that the theme replaces.

use files_ops::loader::{ALL_SIDES, IconTask, LIST_SIDES, Loaded, Need, TILE_SIDES};
use stilra_sys::time::monotonic_ns;

use super::App;

/// The longest the first frame waits for artwork, from the latest request.
const LIMIT_NS: u64 = 100_000_000;

#[derive(Default)]
pub(super) struct FirstIcons {
    pending: u32,
    due: u64,
}

impl FirstIcons {
    fn request(&mut self, now: u64) {
        self.pending += 1;
        self.due = now + LIMIT_NS;
    }

    pub(super) fn arrived(&mut self) {
        self.pending = self.pending.saturating_sub(1);
    }

    pub(super) fn ready(&self, now: u64) -> bool {
        self.pending == 0 || now >= self.due
    }

    pub(super) fn due(&self, now: u64) -> Option<u64> {
        (!self.ready(now)).then_some(self.due)
    }
}

impl App {
    /// Starts the sidebar and folder symbols, plus tile artwork when Grid is showing.
    pub(super) fn load_first_icons(&mut self) {
        let now = monotonic_ns();

        if self.lanes.icons(IconTask::Symbols) {
            self.services.first_icons.request(now);
        }

        if self.settings.grid.active && self.lanes.icons(IconTask::Tiles) {
            self.services.tile_symbols_requested = true;
            self.services.first_icons.request(now);
        }
    }

    /// Queues a batch of file types. The first batch before the first frame loads only the
    /// sides the current view draws and holds the frame; the rest follow lazily.
    pub(super) fn load_file_types(&mut self, keys: Vec<String>, first_batch: bool) {
        let before_frame = self.window.first_frame < super::window::FirstFrame::Submitted;

        if !(first_batch && before_frame) {
            self.lanes
                .icons(IconTask::Types(keys, ALL_SIDES, Need::Show));
            return;
        }

        let (shown, later) = if self.settings.grid.active {
            (TILE_SIDES, LIST_SIDES)
        } else {
            (LIST_SIDES, TILE_SIDES)
        };

        if self
            .lanes
            .icons(IconTask::Types(keys.clone(), shown, Need::Gate))
        {
            self.services.first_icons.request(monotonic_ns());
            self.lanes.icons(IconTask::Types(keys, later, Need::Spare));
        }
    }

    pub(super) fn icons_ready(&self, now: u64) -> bool {
        self.window.first_frame >= super::window::FirstFrame::Submitted
            || self.services.first_icons.ready(now)
    }

    /// Hands loaded artwork to the painter and repaints what shows it.
    pub(super) fn icons_loaded(&mut self, loaded: Loaded) {
        match loaded {
            Loaded::FileSymbols(symbols) => {
                self.services.first_icons.arrived();
                self.window.shapes.add_file_symbols(symbols);

                if let Some(viewport) = &mut self.window.viewport {
                    viewport.invalidate();
                }

                self.invalidate();
                self.trace.emit(format_args!(
                    "files-symbols-ready ns={}",
                    monotonic_ns() - self.trace.start
                ));
            }
            Loaded::TileSymbols(symbols) => {
                self.services.first_icons.arrived();
                self.window.shapes.add_file_symbols(symbols);

                if self.settings.grid.active {
                    self.damage.add(self.layout.list.area());
                }

                self.trace.emit(format_args!(
                    "files-tile-symbols-ready ns={}",
                    monotonic_ns() - self.trace.start
                ));
            }
            Loaded::FileTypes(types, need) => {
                if need == Need::Gate {
                    self.services.first_icons.arrived();
                }

                for art in self.list.types.resolved(types) {
                    self.window.shapes.add_file_art(art);
                }

                if need != Need::Spare {
                    self.damage.add(self.layout.list.area());
                }

                self.trace.emit(format_args!(
                    "files-types-ready ns={}",
                    monotonic_ns() - self.trace.start
                ));
            }
            _ => {}
        }
    }
}
