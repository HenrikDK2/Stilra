use stilra_app::{Runtime, system_bus::ServiceEvent};
use stilra_sys::time::monotonic_ns;

use files_ops::network::Location;

use super::{
    App, Focus, Phase,
    fields::Authentication,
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
            ServiceEvent::Disconnected if app.network_pending() => {
                stilra_log::warn!(
                    "network",
                    request = app.network.token,
                    "session bus disconnected"
                );
                app.network_failed(
                    app.network.token,
                    "The network service disconnected. Retry the connection.".into(),
                );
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

    fn network_pending(&self) -> bool {
        self.network.dialog.as_ref().is_some_and(|dialog| {
            dialog.phase != Phase::Ready
                || dialog.discovery.is_some()
                || dialog
                    .authentication
                    .as_ref()
                    .is_some_and(|auth| auth.challenge.is_some())
        })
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
            } if self.network.accepts(request) => {
                stilra_log::info!("network", request = request, "showing network sign-in");
                let retry = self
                    .network
                    .dialog
                    .as_ref()
                    .and_then(|dialog| dialog.authentication.as_ref())
                    .is_some_and(|auth| auth.request == Some(request));
                if let Some(dialog) = &mut self.network.dialog {
                    dialog.discovery = None;
                    if let Some(auth) = &mut dialog.authentication {
                        auth.update(challenge, prompt);
                    } else {
                        dialog.authentication = Some(Authentication::new(challenge, prompt));
                    }
                    dialog.error = retry.then(|| {
                        "Sign-in was not accepted. Check the account, domain and password.".into()
                    });
                    let auth = dialog.authentication.as_mut().expect("network sign-in");
                    auth.request = Some(request);
                    dialog.phase = Phase::Ready;
                    let focus = if auth.prompt.username() && auth.username.is_empty() {
                        Focus::Username
                    } else if auth.prompt.password() {
                        Focus::Password
                    } else {
                        Focus::Open
                    };
                    dialog.focus.goto(focus as usize, monotonic_ns());
                }
                if retry {
                    self.notify_network_error(
                        "Sign-in was not accepted. Check the account, domain and password.",
                    );
                }
                self.invalidate();
            }
            Event::Ready {
                request,
                location,
                path,
            } if self.network.accepts(request) => {
                if let Some(path) = path {
                    self.network_ready(request, path);
                } else {
                    self.list_network(request, location);
                }
            }
            Event::Failed { request, error } if self.network.accepts(request) => {
                failed(request, "mount", &error);
                self.network_failed(request, error.to_string());
            }
            _ => {}
        }
    }

    pub(super) fn answer_network(&mut self) {
        let Some(dialog) = &mut self.network.dialog else {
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
