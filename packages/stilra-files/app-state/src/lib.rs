//! Shared application state (`App<D>`) and domain state containers for `stilra-files`.
//! Concrete Wayland host `D` is monomorphized at the binary root (`stilra-files`),
//! enabling zero-`dyn` static dispatch across all extracted UI controller crates.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod core_ops;
pub mod host;
pub mod input;
pub mod instance;
pub mod menu;
pub mod mounts;
pub mod network;
pub mod pathbar;
pub mod services;
pub mod viewer;
pub mod wayland;
pub mod window;

pub use host::Host;

use std::{path::PathBuf, sync::Arc};

use files_dialogs::{Operations, flash::Flash, layout::Layout};
use files_menu::PendingMenu;
use files_navigation::Navigation;
use files_ops::lanes::Lanes;
use files_picker::Picker;
use files_properties::{Dialog as PropertiesDialog, Watch as PropertiesWatch};
use files_sidebar::Sidebar;
use files_view::{
    filter::Filter,
    grid::Thumbnails,
    list::{DetailsState, List},
    paint::ScrollPaint,
    search::Search,
    theme::Settings,
};
use stilra_app::{
    Size,
    ui::{Damage, IconKind, Text, widgets::Segmented},
};
use stilra_sys::{inotify::DirectoryWatch, time::monotonic_ns};

use self::{
    input::Input,
    instance::WindowRequests,
    menu::PopupMenu,
    mounts::Mounts,
    pathbar::PathBar,
    services::Services,
    viewer::Embedded,
    wayland::WaylandClipboard,
    window::{Role, Window},
};

/// Request IDs shared across windows and service lanes, above listing generations.
#[inline]
pub fn next_token() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub struct App<D: 'static> {
    pub picker: Option<Picker>,
    pub viewer: Option<Embedded>,
    pub window: Window<D>,
    pub seat: stilra_app::wl::Seat<Role>,
    pub settings: Settings,
    pub config: PathBuf,
    pub instance: WindowRequests,
    pub view_size: Size,
    pub layout: Layout,
    pub view_toggle: Segmented<[IconKind; 2]>,
    pub damage: Damage,
    pub text: Text,
    pub zone: stilra_time::TimeZone,
    pub details: DetailsState,
    pub sidebar: Sidebar,
    pub mounts: Mounts,
    pub list: List,
    pub thumbnails: Thumbnails,
    pub navigation: Navigation,
    pub network: network::Network<D>,
    pub pathbar: PathBar,
    pub input: Input,
    pub filter: Filter,
    pub search: Search,
    pub menu: Option<PopupMenu>,
    pub pending_menu: Option<PendingMenu>,
    pub menu_serial: Option<u32>,
    pub menu_icons: stilra_app::ui::icon::Icons,
    pub properties: Option<PropertiesDialog>,
    pub flash: Flash,
    pub property_watch: stilra_app::ServiceHandle<PropertiesWatch>,
    pub ops: Operations,
    pub clipboard: files_ops::fileops::clipboard::Clipboard,
    pub wayland_clipboard: Option<WaylandClipboard>,
    pub watch: Arc<DirectoryWatch>,
    pub lanes: Lanes,
    pub services: Services<D>,
    pub status: String,
    pub started: bool,
    pub metadata_for_change: bool,
    pub pending_list_trace: Option<u64>,
    pub pending_changes: usize,
    pub scroll_paint: ScrollPaint,
    pub trace: Trace,
}

pub struct Trace {
    pub enabled: bool,
    pub archiver_ready: Option<PathBuf>,
    pub start: u64,
}

impl Trace {
    pub fn new() -> Self {
        Self {
            enabled: stilra_sys::test_var!("WM_FILES_TRACE").is_some(),
            archiver_ready: stilra_sys::test_var!("WM_FILES_TRACE_ARCHIVER_READY")
                .map(PathBuf::from),
            start: monotonic_ns(),
        }
    }

    pub fn archiver_ready(&self) {
        if let Some(path) = &self.archiver_ready
            && let Err(error) = std::fs::File::create(path)
        {
            stilra_log::warn!("app", "files: could not signal archiver readiness: {error}");
        }
    }

    #[inline]
    pub fn emit(&self, message: std::fmt::Arguments<'_>) {
        if self.enabled {
            // Windows can inherit the same stderr pipe from their parent.
            let line = format!("{message}\n");
            if std::io::Write::write_all(&mut std::io::stderr().lock(), line.as_bytes()).is_err() {
                // Best-effort stderr trace; avoid recursive logging on a broken pipe.
            }
        }
    }
}

impl Default for Trace {
    fn default() -> Self {
        Self::new()
    }
}

impl<D: 'static> App<D> {
    pub fn sample_memory(&self) {
        let bytes = self.thumbnails.tiles.retained_bytes();
        stilra_app::profiling::memory("memory:Thumbnail cache", bytes, 0, (0, 0));
        stilra_app::profiling::text(&self.text);
    }

    #[inline]
    pub fn invalidate(&mut self) {
        self.damage.add(self.layout.full);
    }

    #[inline]
    pub fn current(&self) -> &std::path::Path {
        self.navigation.history.path()
    }

    #[inline]
    pub fn double_click(&self, previous: u32, now: u32) -> bool {
        files_view::click::within(previous, now, self.settings.double_click_ms)
    }

    #[inline]
    pub fn animation_time(&self) -> Option<u64> {
        (self.settings.animations == files_view::theme::Animations::On)
            .then(stilra_sys::time::monotonic_ns)
    }

    #[inline]
    pub fn update_list_date(&mut self) -> stilra_time::Date {
        let (today, changed) = self
            .details
            .update_date(self.settings.grid.active, &self.zone);
        if changed {
            self.damage.add(self.layout.list.area());
        }
        today
    }
}
