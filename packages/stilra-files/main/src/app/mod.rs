mod host;
mod instance;
mod ops_ui;
mod services;
mod window;

pub(super) use files_app_input::picker;
use files_app_input::prelude::*;
use files_app_nav::prelude::*;
pub(super) use files_app_nav::{navigation, paint, sidebar};
pub(super) use files_app_ops::menu;
pub(super) use files_app_state::{Trace, next_token};
pub(super) use files_dialogs::layout;
pub(super) use files_view::{filter, list, theme};

use std::{
    ops::{Deref, DerefMut},
    path::PathBuf,
};

use self::layout::Layout;

pub(super) struct App(pub(super) files_app_state::App<Self>);

impl Deref for App {
    type Target = files_app_state::App<Self>;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for App {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl App {
    fn sample_memory(&self) {
        self.0.sample_memory();
    }

    fn invalidate(&mut self) {
        self.0.invalidate();
    }

    fn configure_main(&mut self, configure: &stilra_app::wl::Configure) {
        let app = &mut self.0;
        let previous = (app.view_size, app.window.maximized, app.window.first_frame);

        if configure.size.width > 0 {
            app.view_size.width = configure.size.width;
        }

        if configure.size.height > 0 {
            app.view_size.height = configure.size.height;
        }

        app.window.maximized = configure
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

        let entering_suspend = app.window.visibility != window::Visibility::Suspended
            && visibility == window::Visibility::Suspended;
        app.window.visibility = visibility;
        if let Some(viewer) = &mut app.viewer {
            viewer.set_hidden(visibility == window::Visibility::Suspended);
        }

        app.window.first_frame = app.window.first_frame.max(window::FirstFrame::Configured);

        // PERF: P-files-suspended-reclaim
        // opt-switch: owner=lead since=2026-12-17 untested
        if entering_suspend && stilra_sys::opt!("xdg-suspended-state") {
            stilra_sys::opt_active!("xdg-suspended-state");
            app.reclaim_suspended();
        }

        // Focus changes configure only the activated state, which the window does not
        // draw: a relayout would repaint the whole window for nothing.
        if previous != (app.view_size, app.window.maximized, app.window.first_frame) {
            relayout_state(app);
        }
    }
}

pub(super) fn apply_filter_state(app: &mut files_app_state::App<App>) {
    apply_filter_preserving_state(app, filter::Focus::capture(&app.list));
}

pub(super) fn apply_filter_preserving_state(
    app: &mut files_app_state::App<App>,
    focus: filter::Focus,
) {
    app.cancel_marquee();
    app.sidebar.browsing = app.ops.picking_folder();
    app.sync_sharing_menu();
    app.thumbnails.replan();
    if app.search.active() {
        app.list.entries.order_search(app.search.sort);
    } else if app.picker.is_some() || app.sidebar.browsing {
        app.filter.apply(
            &mut app.list.entries,
            app.settings.sort,
            app.settings.hidden,
            app.sidebar.browsing,
        );
    } else {
        app.list
            .entries
            .view(app.settings.sort, app.settings.hidden, "");
    }

    if let Some(picker) = &app.picker {
        app.list
            .entries
            .retain_visible(|name, kind| picker.visible(std::path::Path::new(name), kind));
    }

    let count = app.list.entries.visible().len();
    app.list.scroll = app.list.scroll.clamp(0, app.layout.max_scroll(count));
    focus.restore(&mut app.list);
    app.reconcile_rename();
    app.update_drop_action();
}

pub(super) fn finish_removal_state(app: &mut files_app_state::App<App>, focus: filter::Focus) {
    app.cancel_marquee();
    app.sync_sharing_menu();
    app.thumbnails.replan();
    app.list.finish_removal(app.layout, focus);
    app.reconcile_rename();
    app.update_drop_action();
    app.damage.add(app.layout.list.area());
    app.damage.add(app.layout.footer);
}

pub(super) fn relayout_state(app: &mut files_app_state::App<App>) {
    app.cancel_marquee();
    let previous = app.layout;
    app.layout = Layout::new(
        app.view_size,
        app.sidebar_edge(),
        app.settings.grid,
        app.details.widths,
        app.settings.details_widths,
        app.picker.as_ref().map(picker::Picker::mode),
    );

    app.place_dialog();
    app.ops.reserve_folder_controls(&mut app.layout);
    if app.layout.columns != previous.columns || app.layout.details != previous.details {
        app.cancel_details_gesture();
    }

    app.list.scroll = app
        .list
        .scroll
        .clamp(0, app.layout.max_scroll(app.list.entries.visible().len()));
    layout_pathbar_state(app);
    layout_network_state(app);
    app.drop_layout_changed();
    app.refresh_main_feedback();
    app.invalidate();
}

pub(super) fn layout_pathbar_state(app: &mut files_app_state::App<App>) {
    if !app.services.text_pending || app.window.first_frame >= window::FirstFrame::Submitted {
        app.pathbar.layout(
            app.layout.path,
            app.navigation.history.path(),
            &mut app.text,
            app.window.target.scale(),
        );
    }
}

pub(super) fn layout_network_state(app: &mut files_app_state::App<App>) {
    app.network.relayout();
    app.anchor_sharing();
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
