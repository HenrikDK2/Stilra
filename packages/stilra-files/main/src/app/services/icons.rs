//! Theme artwork for the first view loads beside the listing, and the first frame
//! waits for it so it never shows built-in glyphs that the theme replaces.

use files_ops::loader::{ALL_SIDES, IconTask, LIST_SIDES, Loaded, Need, TILE_SIDES};
use stilra_sys::time::monotonic_ns;

use super::App;

pub(super) fn load_file_types_state(
    app: &mut files_app_state::App<App>,
    keys: Vec<String>,
    first_batch: bool,
) {
    let before_frame = app.window.first_frame < super::window::FirstFrame::Submitted;

    if !(first_batch && before_frame) {
        app.lanes
            .icons(IconTask::Types(keys, ALL_SIDES, Need::Show));
        return;
    }

    let (shown, later) = if app.settings.grid.active {
        (TILE_SIDES, LIST_SIDES)
    } else {
        (LIST_SIDES, TILE_SIDES)
    };

    if app
        .lanes
        .icons(IconTask::Types(keys.clone(), shown, Need::Gate))
    {
        app.services.first_icons.request(monotonic_ns());
        app.lanes.icons(IconTask::Types(keys, later, Need::Spare));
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

    pub(super) fn icons_ready(&self, now: u64) -> bool {
        self.window.first_frame >= super::window::FirstFrame::Submitted
            || self.services.first_icons.ready(now)
    }

    /// Hands loaded artwork to the painter and repaints what shows it.
    pub(super) fn icons_loaded(&mut self, loaded: Loaded) {
        match loaded {
            Loaded::FileSymbols(symbols) => {
                stilra_app::profiling::phase("startup:symbols-ready");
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
                let app = &mut self.0;
                app.services.first_icons.arrived();
                app.window.shapes.add_file_symbols(symbols);

                if app.settings.grid.active {
                    app.damage.add(app.layout.list.area());
                }

                app.trace.emit(format_args!(
                    "files-tile-symbols-ready ns={}",
                    monotonic_ns() - app.trace.start
                ));
            }
            Loaded::FileTypes(types, need) => {
                let app = &mut self.0;
                if need == Need::Gate {
                    app.services.first_icons.arrived();
                }

                for art in app.list.types.resolved(types) {
                    app.window.shapes.add_file_art(art);
                }

                if need != Need::Spare {
                    app.damage.add(app.layout.list.area());
                }

                app.trace.emit(format_args!(
                    "files-types-ready ns={}",
                    monotonic_ns() - app.trace.start
                ));
            }
            _ => {}
        }
    }
}
