mod bindings;
mod click;
mod filter;
mod flash;
mod grid;
mod input;
mod instance;
mod layout;
mod list;
mod menu;
mod mounts;
mod navigation;
mod network;
mod open_with;
mod ops_ui;
mod paint;
mod pathbar;
mod picker;
mod properties;
mod search;
mod services;
mod sidebar;
mod theme;
mod viewer;
mod viewport;
mod window;

use std::{path::PathBuf, sync::Arc};

use files_ops::lanes::Lanes;
use stilra_app::{
    Size,
    ui::{Damage, IconKind, Text, widgets::Segmented},
};

use stilra_sys::{inotify::DirectoryWatch, time::monotonic_ns};

use self::{
    filter::Filter, input::Input, layout::Layout, list::List, menu::PopupMenu, mounts::Mounts,
    navigation::Navigation, pathbar::PathBar, services::Services, sidebar::Sidebar,
    theme::Settings, window::Window,
};

/// Request IDs shared across windows and service lanes, above listing generations.
fn next_token() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1 << 63);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

struct App {
    picker: Option<picker::Picker>,
    viewer: Option<viewer::Embedded>,
    window: Window,
    seat: stilra_app::wl::Seat<window::Role>,
    settings: Settings,
    config: PathBuf,
    instance: instance::WindowRequests,
    view_size: Size,
    layout: Layout,
    view_toggle: Segmented<[IconKind; 2]>,
    damage: Damage,
    text: Text,
    zone: stilra_time::TimeZone,
    details: list::DetailsState,
    sidebar: Sidebar,
    mounts: Mounts,
    list: List,
    thumbnails: grid::Thumbnails,
    navigation: Navigation,
    network: network::Network,
    pathbar: PathBar,
    input: Input,
    filter: Filter,
    search: search::Search,
    menu: Option<PopupMenu>,
    pending_menu: Option<menu::PendingMenu>,
    menu_serial: Option<u32>,
    menu_icons: stilra_app::ui::icon::Icons,
    properties: Option<properties::Dialog>,
    flash: flash::Flash,
    property_watch: stilra_app::ServiceHandle<properties::Watch>,
    ops: ops_ui::Operations,
    clipboard: files_ops::fileops::clipboard::Clipboard,
    wayland_clipboard: Option<ops_ui::WaylandClipboard>,
    watch: Arc<DirectoryWatch>,
    lanes: Lanes,
    services: Services,
    status: String,
    started: bool,
    metadata_for_change: bool,
    pending_list_trace: Option<u64>,
    pending_changes: usize,
    scroll_paint: paint::ScrollPaint,
    trace: Trace,
}

struct Trace {
    enabled: bool,
    archiver_ready: Option<PathBuf>,
    start: u64,
}

impl Trace {
    fn new() -> Self {
        Self {
            enabled: stilra_sys::test_var!("WM_FILES_TRACE").is_some(),
            archiver_ready: stilra_sys::test_var!("WM_FILES_TRACE_ARCHIVER_READY")
                .map(PathBuf::from),
            start: monotonic_ns(),
        }
    }

    fn archiver_ready(&self) {
        if let Some(path) = &self.archiver_ready
            && let Err(error) = std::fs::File::create(path)
        {
            stilra_log::warn!("app", "files: could not signal archiver readiness: {error}");
        }
    }

    fn emit(&self, message: std::fmt::Arguments<'_>) {
        if self.enabled {
            // Windows can inherit the same stderr pipe from their parent.
            let line = format!("{message}\n");
            let _ = std::io::Write::write_all(&mut std::io::stderr().lock(), line.as_bytes());
        }
    }
}

impl App {
    fn sample_memory(&self) {
        let bytes = self.thumbnails.tiles.retained_bytes();
        stilra_app::profiling::memory("memory:Thumbnail cache", bytes, 0, (0, 0));
        stilra_app::profiling::text(&self.text);
    }

    fn invalidate(&mut self) {
        self.damage.add(self.layout.full);
    }

    fn apply_filter(&mut self) {
        self.apply_filter_preserving(filter::Focus::capture(&self.list));
    }

    fn apply_filter_preserving(&mut self, focus: filter::Focus) {
        self.cancel_marquee();
        self.sidebar.browsing = self.ops.picking_folder();
        self.sync_sharing_menu();
        self.thumbnails.replan();
        if self.search.active() {
            self.list.entries.order_search(self.search.sort);
        } else if self.picker.is_some() || self.sidebar.browsing {
            self.filter.apply(
                &mut self.list.entries,
                self.settings.sort,
                self.settings.hidden,
                self.sidebar.browsing,
            );
        } else {
            self.list
                .entries
                .view(self.settings.sort, self.settings.hidden, "");
        }

        if let Some(picker) = &self.picker {
            self.list
                .entries
                .retain_visible(|name, kind| picker.visible(std::path::Path::new(name), kind));
        }

        let count = self.list.entries.visible().len();
        self.list.scroll = self.list.scroll.clamp(0, self.layout.max_scroll(count));
        focus.restore(&mut self.list);
        self.reconcile_rename();
        self.update_drop_action();
    }

    fn finish_removal(&mut self, focus: filter::Focus) {
        self.cancel_marquee();
        self.sync_sharing_menu();
        self.thumbnails.replan();
        self.list.finish_removal(self.layout, focus);
        self.reconcile_rename();
        self.update_drop_action();
        self.damage.add(self.layout.list.area());
        self.damage.add(self.layout.footer);
    }

    fn configure_main(&mut self, configure: &stilra_app::wl::Configure) {
        let previous = (
            self.view_size,
            self.window.maximized,
            self.window.first_frame,
        );

        if configure.size.width > 0 {
            self.view_size.width = configure.size.width;
        }

        if configure.size.height > 0 {
            self.view_size.height = configure.size.height;
        }

        self.window.maximized = configure
            .states
            .contains(stilra_app::wl::xdg::State::Maximized);
        let visibility = if configure
            .states
            .contains(stilra_app::wl::xdg::State::Suspended)
        {
            window::Visibility::Suspended
        } else {
            window::Visibility::Visible
        };
        let entering_suspend = self.window.visibility != window::Visibility::Suspended
            && visibility == window::Visibility::Suspended;
        self.window.visibility = visibility;
        if let Some(viewer) = &mut self.viewer {
            viewer.set_hidden(visibility == window::Visibility::Suspended);
        }
        self.window.first_frame = self.window.first_frame.max(window::FirstFrame::Configured);

        // PERF: P-files-suspended-reclaim
        // opt-switch: owner=lead since=2026-12-17 untested
        if entering_suspend && stilra_sys::opt!("xdg-suspended-state") {
            stilra_sys::opt_active!("xdg-suspended-state");
            self.reclaim_suspended();
        }

        // Focus changes configure only the activated state, which the window does not
        // draw: a relayout would repaint the whole window for nothing.
        if previous
            != (
                self.view_size,
                self.window.maximized,
                self.window.first_frame,
            )
        {
            self.relayout();
        }
    }

    fn relayout(&mut self) {
        self.cancel_marquee();
        let previous = self.layout;
        self.layout = Layout::new(
            self.view_size,
            self.sidebar_edge(),
            self.settings.grid,
            self.details.widths,
            self.settings.details_widths,
            self.picker.as_ref().map(picker::Picker::mode),
        );

        self.place_dialog();
        self.ops.reserve_folder_controls(&mut self.layout);
        if self.layout.columns != previous.columns || self.layout.details != previous.details {
            self.cancel_details_gesture();
        }

        self.list.scroll = self
            .list
            .scroll
            .clamp(0, self.layout.max_scroll(self.list.entries.visible().len()));
        self.layout_pathbar();
        self.layout_network();
        self.drop_layout_changed();
        self.refresh_main_feedback();
        self.invalidate();
    }

    fn layout_pathbar(&mut self) {
        if !self.services.text_pending || self.window.first_frame >= window::FirstFrame::Submitted {
            self.pathbar.layout(
                self.layout.path,
                self.navigation.history.path(),
                &mut self.text,
                self.window.target.scale(),
            );
        }
    }

    fn layout_network(&mut self) {
        self.network.relayout();
        self.anchor_sharing();
    }
}

pub fn run(config: PathBuf, path: Option<PathBuf>) -> std::io::Result<()> {
    instance::run(config, path)
}

pub fn run_picker(
    config: PathBuf,
    request: stilra_desktop::file_picker::PickerRequest,
) -> std::io::Result<()> {
    instance::run_picker(config, request)
}
