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
        if let Ok(link) = runtime.prepare_service::<MountService>() {
            link.on_event(|app, event| match event {
                ServiceEvent::Message(Some(event)) => app.network_event(event),
                ServiceEvent::Disconnected if app.network.open() => app.network_failed(
                    app.network.token,
                    "Network connection was interrupted. Try again.".into(),
                ),
                _ => {}
            });
            self.network.service = Some(link);
        }
    }

    pub(super) fn mount_network(&mut self, location: Location) {
        let request = self.network.token;
        let result = self.network.service.as_ref().map(|link| {
            link.start()?;
            link.command(|mount, bus| mount.open(bus, request, location))
        });

        if !matches!(result, Some(Ok(()))) {
            self.network_failed(
                request,
                "Could not reach the network service. Check that GVfs is available.".into(),
            );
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
            } if self.network.accepts(request) => {
                if let Some(dialog) = &mut self.network.dialog {
                    if let Some(auth) = &mut dialog.authentication {
                        auth.update(challenge, prompt);
                        dialog.error = Some("Sign-in was not accepted. Try again.".into());
                    } else {
                        dialog.authentication = Some(Authentication::new(challenge, prompt));
                    }
                    let auth = dialog.authentication.as_ref().expect("network sign-in");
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
            Event::Failed { request, error } => self.network_failed(request, error.to_string()),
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

        if !matches!(result, Some(Ok(()))) {
            self.network_failed(request, "Could not submit sign-in. Try again.".into());
        }

        self.invalidate();
    }

    pub(in crate::app) fn network_deadline(&mut self, now: u64) -> Option<u64> {
        let due = self
            .network
            .service
            .as_ref()?
            .state(MountService::next_deadline)
            .flatten()?;

        if now < due {
            return Some(due);
        }

        let result = self
            .network
            .service
            .as_ref()?
            .command(|mount, bus| mount.expire(bus, now));

        match result {
            Ok(Some(event)) => self.network_event(event),
            Ok(None) => {}
            Err(_) => self.network_failed(
                self.network.token,
                "Network request timed out. Try again.".into(),
            ),
        }

        self.network
            .service
            .as_ref()?
            .state(MountService::next_deadline)?
    }
}
