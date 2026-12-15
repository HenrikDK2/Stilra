use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_ops::{
    lanes::Priority,
    loader::Task,
    network::{Entry, Location, Request},
};
use stilra_sys::time::monotonic_ns;

use super::{App, Dialog, Focus, Phase, discovery::Discovery, status};
use crate::app::{menu::PopupMenu, navigation::Direction, sidebar::Sidebar};

pub(super) fn omit_known_servers(location: &Location, entries: &mut Vec<Entry>, sidebar: &Sidebar) {
    if !location.lists_servers() {
        return;
    }
    let mounted = sidebar.mounted_shares();
    entries.retain(|entry| {
        !mounted
            .iter()
            .chain(sidebar.saved_shares.iter().map(|saved| &saved.location))
            .any(|known| known.same_server(&entry.location))
    });
}

fn display_address(location: &Location) -> &str {
    if *location == Location::root() {
        ""
    } else {
        location.uri()
    }
}

impl super::Network {
    pub(in crate::app) fn active_action(&self, direct: bool) -> bool {
        self.dialog
            .as_ref()
            .is_some_and(|dialog| (dialog.phase == Phase::Direct) == direct)
    }
}

impl App {
    pub(super) fn prepare_network(&mut self) -> bool {
        if self.ops.overlays_list() || self.flash.open() || self.viewer_open() {
            return false;
        }

        self.close_network();
        self.hide_menu();
        self.cancel_marquee();
        self.cancel_file_drag();
        self.file_drag_pointer(stilra_app::wl::PointerEvent::Leave);
        self.grab_scroll();
        self.pathbar.edit = None;
        true
    }

    pub(in crate::app) fn connect_smb(&mut self) {
        if self.prepare_network() {
            self.show_network(Dialog::connect(monotonic_ns()), None);
        }
    }

    pub(in crate::app) fn open_network(&mut self, address: Option<&str>) {
        if !self.prepare_network() {
            return;
        }
        let mut dialog = Dialog::new();
        let location = address.map_or_else(|| Ok(Location::root()), Location::parse);
        if let Some(address) = address
            && location.is_err()
        {
            if address.contains('@') {
                dialog.rejected_credentials = true;
            } else {
                dialog.set_address(address);
            }
            dialog.enter_manual(monotonic_ns());
        }

        self.show_network(dialog, location.ok());
    }

    fn show_network(&mut self, dialog: Dialog, location: Option<Location>) {
        self.network.dialog = Some(dialog);
        self.layout_network();
        self.drop_layout_changed();
        if let Some(location) = location {
            self.visit_network(location, false);
        }

        self.invalidate();
        self.refresh_main_feedback();
    }

    pub(in crate::app) fn close_network(&mut self) {
        if !self.network.open() {
            return;
        }

        self.cancel_network_request();

        if self.network.dialog.take().is_some() || self.network.sharing.take().is_some() {
            self.invalidate();
            self.refresh_main_feedback();
        }
    }

    pub(super) fn cancel_network_request(&mut self) {
        if let Some(stop) = self.network.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        let token = self.network.token;

        if token != 0 {
            self.lanes.cancel(token);

            if let Some(service) = &self.network.service {
                let _ = service.command(|mount, bus| mount.cancel(bus, token));
            }
        }

        self.network.token = PopupMenu::next_token();
    }

    pub(super) fn visit_network(&mut self, location: Location, retry: bool) {
        self.status.clear();
        self.cancel_network_request();
        let Some(dialog) = &mut self.network.dialog else {
            return;
        };

        if !retry {
            dialog.authentication = None;
            dialog.focus.goto(Focus::Open as usize, monotonic_ns());
        }
        dialog.manual = false;

        dialog.location = location.clone();
        dialog.discovery = None;
        dialog.set_address(display_address(&location));
        dialog.phase = Phase::Connecting;
        dialog.error = None;
        dialog.entries.clear();
        dialog.selected = None;
        dialog.scroll.set_count(0);
        dialog.pointer = Default::default();
        self.layout_network();
        self.mount_network(location);
        self.invalidate();
    }

    pub(super) fn list_network(&mut self, token: u64, location: Location) {
        if !self.network.accepts(token) {
            return;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let request = Request {
            location,
            stop: stop.clone(),
        };
        self.network.stop = Some(stop);

        if self
            .lanes
            .load(token, None, Priority::Visible, Task::NetworkList(request))
        {
            if let Some(dialog) = &mut self.network.dialog {
                let refreshing = dialog.phase == Phase::Ready && dialog.discovery.is_some();
                if !refreshing {
                    dialog.discovery = Discovery::start(&dialog.location, monotonic_ns());
                }
                dialog.phase = if refreshing {
                    Phase::Discovering
                } else {
                    Phase::Listing
                };
                dialog.authentication = None;
            }
        } else {
            self.network_failed(
                token,
                "Network request could not be started. Try again.".into(),
            );
        }

        self.invalidate();
    }

    pub(in crate::app) fn network_listed(
        &mut self,
        token: u64,
        location: Location,
        result: std::io::Result<Vec<Entry>>,
    ) {
        if !self.network.accepts(token) {
            return;
        }

        let Some(dialog) = &self.network.dialog else {
            return;
        };
        if !matches!(dialog.phase, Phase::Listing | Phase::Discovering)
            || dialog.location != location
        {
            return;
        }

        match result {
            Ok(mut entries) => {
                omit_known_servers(&location, &mut entries, &self.sidebar);
                let relayout = !dialog.manual
                    && (dialog.phase == Phase::Listing || dialog.entries.len() != entries.len());
                self.network
                    .listed(token, &location, entries, monotonic_ns());
                if relayout {
                    self.layout_network();
                }
            }
            Err(error) => self.network_failed(token, status::listing_error(error.kind()).into()),
        }

        self.invalidate();
    }

    pub(super) fn network_failed(&mut self, token: u64, message: String) {
        if !self.network.accepts(token) {
            return;
        }

        self.notify_network_error(&message);
        self.report(message.clone());
        self.cancel_network_request();

        if let Some(dialog) = &mut self.network.dialog {
            dialog.phase = Phase::Ready;
            dialog.discovery = None;
            dialog.error = Some(message);

            if let Some(auth) = &mut dialog.authentication {
                auth.challenge = None;
                dialog.focus.goto(Focus::Open as usize, monotonic_ns());
                dialog.pointer = Default::default();
            } else if !dialog.manual {
                dialog.focus_browser(monotonic_ns());
                self.layout_network();
            }
        }

        self.invalidate();
    }

    pub(super) fn open_network_choice(&mut self) {
        let Some(dialog) = &mut self.network.dialog else {
            return;
        };

        if !dialog.enabled(Focus::Open) {
            if dialog.manual && dialog.address.value().contains('@') {
                dialog.set_address("");
                dialog.rejected_credentials = true;
                dialog.focus.goto(Focus::Address as usize, monotonic_ns());
            }
            return;
        }
        if dialog.authentication.is_some() {
            self.answer_network();
        } else if let Some(location) = dialog.primary_destination() {
            self.visit_network(location, false);
        }
    }

    pub(super) fn network_ready(&mut self, token: u64, path: std::path::PathBuf) {
        if self.network.accepts(token) && !self.window.closed {
            self.close_network();
            self.clear_sidebar_focus();
            self.navigate(path, Direction::Visit);
        }
    }
}
