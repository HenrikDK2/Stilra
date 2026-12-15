use stilra_app::{Runtime, system_bus::ServiceEvent};

use files_ops::network::Location;

use super::{
    App, Phase,
    mount::{Event, MountService},
};

impl App {
    pub(in crate::app) fn register_network(&mut self, runtime: &Runtime<'static, Self>) {
        let link = match runtime.prepare_service::<MountService>() {
            Ok(link) => link,
            Err(error) => {
                failed(0, "prepare-session-bus", &error);
                return;
            }
        };
        link.on_event(|app, event| match event {
            ServiceEvent::Message(Some(event)) => app.network_event(event),
            ServiceEvent::Disconnected(reason) if app.network.accepts_mount(app.network.token) => {
                stilra_log::warn!(
                    "network",
                    request = app.network.token,
                    error_kind = reason,
                    "session bus disconnected during GVfs request"
                );
                app.network_failed(app.network.token, disconnect_message(reason).into());
            }
            ServiceEvent::Reconnected => {
                stilra_log::info!("network", "session bus reconnected");
            }
            _ => {}
        });
        self.network.service = Some(link);
    }

    pub(super) fn mount_network(&mut self, location: Location) {
        let request = self.network.token;
        let result = self.network.service.as_ref().map(|link| {
            link.start()?;
            link.command(|mount, bus| mount.open(bus, request, location))
        });

        match result {
            Some(Ok(())) => {}
            Some(Err(error)) => {
                failed(request, "start-mount", &error);
                self.network_failed(request, unavailable().into());
            }
            None => {
                stilra_log::warn!(
                    "network",
                    request = request,
                    bus_environment = bus_environment(),
                    "session bus service is unavailable"
                );
                self.network_failed(request, unavailable().into());
            }
        }
    }

    pub(super) fn network_event(&mut self, event: Event) {
        if self.window.closed {
            self.close_network();
            return;
        }

        match event {
            Event::Authenticate {
                request,
                challenge,
                prompt,
            } if self.network.accepts_mount(request) => {
                stilra_log::info!("network", request = request, "showing network sign-in");
                if let Some(dialog) = self.network.active.browse_mut()
                    && let Some(message) = dialog.authenticate(request, challenge, prompt)
                {
                    self.notify_network_error(message);
                }
                self.invalidate();
            }
            Event::Ready {
                request,
                location,
                path,
            } if self.network.accepts_mount(request) => {
                if let Some(path) = path {
                    self.network_ready(request, path);
                } else {
                    self.list_network(request, location);
                }
            }
            Event::Failed { request, error } if self.network.accepts_mount(request) => {
                failed(request, "mount", &error);
                self.network_failed(request, error.to_string());
            }
            _ => {}
        }
    }

    pub(super) fn answer_network(&mut self) {
        let Some(dialog) = self.network.active.browse_mut() else {
            return;
        };
        let Some(auth) = &mut dialog.authentication else {
            return;
        };
        let Some(challenge) = auth.challenge.take() else {
            let location = dialog.location.clone();
            self.visit_network(location, true);
            return;
        };

        let answer = auth.take_answer();
        dialog.phase = Phase::Connecting;
        dialog.error = None;
        let request = self.network.token;
        let result =
            self.network.service.as_ref().map(|link| {
                link.command(|mount, bus| mount.answer(bus, request, challenge, answer))
            });

        match result {
            Some(Ok(())) => {
                stilra_log::info!("network", request = request, "network sign-in submitted");
            }
            Some(Err(error)) => {
                failed(request, "submit-sign-in", &error);
                self.network_failed(
                    request,
                    "Sign-in could not be sent. Retry the connection.".into(),
                );
            }
            None => self.network_failed(request, unavailable().into()),
        }

        self.invalidate();
    }

    pub(in crate::app) fn network_deadline(&mut self, now: u64) -> Option<u64> {
        self.poll_network_discovery(now);
        let sharing = self.sharing_deadline(now);
        let due = self
            .network
            .service
            .as_ref()
            .and_then(|service| service.state(MountService::next_deadline))
            .flatten();

        if due.is_some_and(|due| now >= due) {
            let result = self
                .network
                .service
                .as_ref()
                .expect("network deadline has a service")
                .command(|mount, bus| mount.expire(bus, now));

            match result {
                Ok(Some(event)) => self.network_event(event),
                Ok(None) => {}
                Err(error) => {
                    failed(self.network.token, "advance-mount", &error);
                    self.network_failed(
                        self.network.token,
                        "The network request stopped. Retry the connection.".into(),
                    );
                }
            }
        }

        self.network
            .service
            .as_ref()
            .and_then(|service| service.state(MountService::next_deadline))
            .flatten()
            .into_iter()
            .chain(self.network_discovery_deadline())
            .chain(sharing)
            .min()
    }
}

fn failed(request: u64, step: &str, error: &std::io::Error) {
    stilra_log::warn!(
        "network",
        request = request,
        step = step,
        error_kind = error.kind(),
        os_error = error.raw_os_error(),
        bus_environment = bus_environment(),
        "network operation failed"
    );
}

fn bus_environment() -> &'static str {
    match std::env::var("DBUS_SESSION_BUS_ADDRESS") {
        Err(_) => "missing-or-invalid",
        Ok(value) if value.is_empty() => "empty",
        Ok(value) if value.starts_with(['\'', '"']) || value.ends_with(['\'', '"']) => "quoted",
        Ok(_) => "present",
    }
}

fn unavailable() -> &'static str {
    match bus_environment() {
        "quoted" => {
            "The session bus address contains shell quotes. Start Files from a fresh desktop session."
        }
        "empty" | "missing-or-invalid" => {
            "The desktop session bus is unavailable. Sign out and back in, then retry."
        }
        _ => "Could not reach the desktop network service. Check that GVfs is running, then retry.",
    }
}

fn disconnect_message(reason: std::io::ErrorKind) -> &'static str {
    use std::io::ErrorKind;
    match reason {
        ErrorKind::InvalidData => "Invalid local D-Bus reply. Check for Files and GVfs updates.",
        ErrorKind::PermissionDenied => "D-Bus denied access. Check desktop session permissions.",
        _ => "Local D-Bus connection lost. Retry or restart Files.",
    }
}

#[test]
fn local_bus_failures_fit_the_single_line_sign_in_notice() {
    use std::io::ErrorKind;
    use stilra_app::ui::{Text, widgets::Modal};
    let font = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../libs/toolkit/font/tests/fixtures/NotoSans.ttf"
    );
    let mut text = Text::new(font, font).without_fallback_discovery();
    for reason in [
        ErrorKind::InvalidData,
        ErrorKind::PermissionDenied,
        ErrorKind::UnexpectedEof,
    ] {
        let detail = disconnect_message(reason);
        assert!(detail.contains("D-Bus"));
        let width = text.measure(detail, Modal::BODY);
        assert!(
            width > 0 && width <= Modal::wrap_width(Modal::inner(480)),
            "{detail}: {width}"
        );
    }
}
