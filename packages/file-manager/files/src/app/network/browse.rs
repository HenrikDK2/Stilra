use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_ops::{
    lanes::Priority,
    loader::Task,
    network::{Entry, Location, Request},
};

use super::{App, Dialog, Focus, Phase, display_address};
use crate::app::{menu::PopupMenu, navigation::Direction};

impl App {
    pub(in crate::app) fn open_network(&mut self, address: Option<&str>) {
        if self.ops.overlays_list() || self.flash.open() || self.viewer_open() {
            return;
        }

        self.close_network();
        self.hide_menu();
        self.cancel_marquee();
        self.cancel_file_drag();
        self.file_drag_pointer(stilra_app::wl::PointerEvent::Leave);
        self.grab_scroll();
        self.pathbar.edit = None;
        let mut dialog = Dialog::new();
        dialog.resize(self.layout.full);

        if let Some(address) = address.filter(|address| !address.contains('@')) {
            dialog.address.replace(address);
        }

        self.network.dialog = Some(dialog);
        self.drop_layout_changed();
        let location = address.map_or_else(|| Ok(Location::root()), Location::parse);

        match location {
            Ok(location) => self.visit_network(location, false),
            Err(error) => self.network_failed(self.network.token, error.to_string()),
        }

        self.invalidate();
        self.refresh_main_feedback();
    }

    pub(in crate::app) fn close_network(&mut self) {
        if !self.network.open() {
            return;
        }

        self.cancel_network_request();

        if self.network.dialog.take().is_some() {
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
        self.cancel_network_request();
        let Some(dialog) = &mut self.network.dialog else {
            return;
        };

        if !retry {
            dialog.authentication = None;
        }

        dialog.location = location.clone();
        dialog.address.replace(display_address(&location));
        dialog.address.end();
        dialog.phase = Phase::Connecting;
        dialog.error = None;
        dialog.entries.clear();
        dialog.selected = None;
        dialog.scroll.set_count(0);
        dialog.pointer = Default::default();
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
                dialog.phase = Phase::Listing;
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

        if !self
            .network
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.phase == Phase::Listing && dialog.location == location)
        {
            return;
        }

        match result {
            Ok(entries) => {
                self.network.listed(token, &location, entries);
            }
            Err(error) => self.network_failed(token, error.to_string()),
        }

        self.invalidate();
    }

    pub(super) fn network_failed(&mut self, token: u64, message: String) {
        if !self.network.accepts(token) {
            return;
        }

        self.cancel_network_request();

        if let Some(dialog) = &mut self.network.dialog {
            dialog.phase = Phase::Ready;
            dialog.error = Some(message);

            if let Some(auth) = &mut dialog.authentication {
                auth.challenge = None;
            }
        }

        self.invalidate();
    }

    pub(super) fn open_network_choice(&mut self) {
        let Some(dialog) = &mut self.network.dialog else {
            return;
        };

        if dialog.busy()
            && (dialog.authentication.is_some()
                || dialog.address.value() == display_address(&dialog.location))
        {
            return;
        }

        if dialog.authentication.is_some() {
            self.answer_network();
            return;
        }

        if dialog.focus() == Focus::Address {
            match Location::parse(dialog.address.value()) {
                Ok(location) => self.visit_network(location, false),
                Err(error) => {
                    if dialog.address.value().contains('@') {
                        dialog.address.replace("");
                    }
                    self.network_failed(self.network.token, error.to_string());
                }
            }
        } else if let Some(location) = dialog.chosen() {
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
