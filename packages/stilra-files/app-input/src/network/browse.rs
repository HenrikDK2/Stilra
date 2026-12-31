use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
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

use files_app_state::{App, Host};
use files_navigation::Direction;

use super::{
    Dialog, Focus, Phase, discovery::Discovery, notification::NetworkNotificationImpl,
    omit_known_servers, service::NetworkServiceImpl, sharing::SharingImpl, status,
};
use crate::input::scrolling::ScrollingImpl;

fn display_address(location: &Location) -> &str {
    if *location == Location::root() {
        ""
    } else {
        location.uri()
    }
}

pub trait NetworkBrowseImpl {
    fn prepare_network(&mut self) -> bool;
    fn open_network(&mut self, address: Option<&str>);
    fn show_network(&mut self, dialog: Dialog, location: Option<Location>);
    fn close_network(&mut self);
    fn cancel_network_request(&mut self);
    fn visit_network(&mut self, location: Location, retry: bool);
    fn list_network(&mut self, token: u64, location: Location);
    fn network_listed(
        &mut self,
        token: u64,
        location: Location,
        result: std::io::Result<Vec<Entry>>,
    );
    fn network_failed(&mut self, token: u64, message: String);
    fn open_network_choice(&mut self);
    fn network_ready(&mut self, token: u64, path: std::path::PathBuf);
}

impl<D: Host> NetworkBrowseImpl for App<D> {
    fn prepare_network(&mut self) -> bool {
        if self.ops.overlays_list() || self.flash.open() || self.viewer_open() {
            return false;
        }

        self.close_network();

        // An operation's question waited behind the dialog that just closed.
        if self.ops.overlays_list() {
            return false;
        }

        self.hide_menu();
        self.cancel_marquee();
        self.cancel_file_drag();
        self.file_drag_pointer(stilra_app::wl::PointerEvent::Leave);
        self.grab_scroll();
        self.pathbar.edit = None;
        true
    }

    fn open_network(&mut self, address: Option<&str>) {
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
            dialog.focus_address(monotonic_ns());
        }

        self.show_network(dialog, location.ok());
    }

    fn show_network(&mut self, dialog: Dialog, location: Option<Location>) {
        self.network.active = super::Active::Browse(Box::new(dialog));
        self.layout_network();
        self.drop_layout_changed();
        if let Some(location) = location {
            self.visit_network(location, false);
        }

        self.invalidate();
        self.refresh_main_feedback();
    }

    fn close_network(&mut self) {
        if !self.network.open() {
            return;
        }

        self.cancel_network_request();
        self.follow_owner_view(false);

        self.network.active = super::Active::Closed;
        self.show_operation_question();
        self.invalidate();
        self.refresh_main_feedback();
    }

    fn cancel_network_request(&mut self) {
        if let Some(stop) = self.network.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }

        let token = self.network.token;

        if token != 0 {
            self.lanes.cancel(token);

            if let Some(service) = &self.network.service
                && let Err(error) = service.command(|mount, bus| mount.cancel(bus, token))
            {
                stilra_log::warn!(
                    "network",
                    token = token,
                    "files: cancel mount failed: {error}"
                );
            }
        }

        self.network.token = crate::app::next_token();
    }

    fn visit_network(&mut self, location: Location, retry: bool) {
        self.status.clear();
        self.cancel_network_request();
        let Some(dialog) = self.network.active.browse_mut() else {
            return;
        };

        if !retry {
            dialog.authentication = None;
            dialog.focus.goto(Focus::Address as usize, monotonic_ns());
        }

        dialog.location = location.clone();
        dialog.discovery = None;
        dialog.set_address(display_address(&location));
        dialog.phase = Phase::Connecting;
        dialog.error = None;

        dialog.pointer = Default::default();
        self.layout_network();
        self.mount_network(location);
        self.invalidate();
    }

    fn list_network(&mut self, token: u64, location: Location) {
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
            if let Some(dialog) = self.network.active.browse_mut() {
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

    fn network_listed(
        &mut self,
        token: u64,
        location: Location,
        result: std::io::Result<Vec<Entry>>,
    ) {
        if !self.network.accepts(token) {
            return;
        }

        let Some(dialog) = self.network.active.browse() else {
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
                self.network
                    .listed(token, &location, entries, monotonic_ns());
            }
            Err(error) => self.network_failed(token, status::listing_error(error.kind()).into()),
        }

        self.invalidate();
    }

    fn network_failed(&mut self, token: u64, message: String) {
        if !self.network.accepts(token) {
            return;
        }

        self.notify_network_error(&message);
        self.report(message.clone());
        self.cancel_network_request();

        if let Some(dialog) = self.network.active.browse_mut() {
            dialog.phase = Phase::Ready;
            dialog.discovery = None;
            dialog.error = Some(message);

            if let Some(auth) = &mut dialog.authentication {
                auth.challenge = None;
                dialog.focus.goto(Focus::Open as usize, monotonic_ns());
                dialog.pointer = Default::default();
            } else {
                if !dialog.enabled(dialog.focus()) {
                    dialog.focus.goto(Focus::Address as usize, monotonic_ns());
                }
                self.layout_network();
            }
        }

        self.invalidate();
    }

    fn open_network_choice(&mut self) {
        let Some(dialog) = self.network.active.browse_mut() else {
            return;
        };

        if !dialog.enabled(Focus::Open) {
            if dialog.authentication.is_none()
                && dialog.address.value().contains('@')
                && dialog.chosen().is_none()
            {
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

    fn network_ready(&mut self, token: u64, path: std::path::PathBuf) {
        if self.network.accepts(token) && !self.window.closed {
            self.close_network();
            self.clear_sidebar_focus();
            self.navigate(path, Direction::Visit);
        }
    }
}
