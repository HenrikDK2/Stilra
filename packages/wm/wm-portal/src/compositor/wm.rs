//! Control part of the private `wm_share_v1` connection: ready, scope
//! requests, grant mirroring, revoke, config. Sources, sessions, pools and
//! topology feeds of the stream handoff (slice S10) live in [`capture`].
//!
//! wm hands the portal this connection through `WAYLAND_SOCKET`. Started any
//! other way (by hand, in flows), the global is absent and the portal runs
//! without wm: no scope requests, no grant mirror.
#[path = "wm/capture.rs"]
mod capture;
#[path = "wm/shortcuts.rs"]
mod shortcuts;
#[path = "wm/topology.rs"]
mod topology;

use crate::{
    picker::{ConsentRequest, PickKind},
    protocol::share::{
        wm_share_consent_v1::{self, WmShareConsentV1},
        wm_share_v1::{self, WmShareV1},
    },
};

use std::{io, os::fd::AsFd};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum,
    backend::WaylandError,
    event_created_child,
    protocol::wl_registry::{self, WlRegistry},
};

/// What wm asked of the portal since the last dispatch.
pub enum WmEvent {
    Scope {
        pid: u32,
        desktop_id: String,
    },
    Revoke {
        id: String,
    },
    /// Config `remember`: true for `ask`, false for `never`.
    Remember(bool),
    Consent(ConsentRequest),
    ConsentCancelled(WmShareConsentV1),
    /// wm opens the picker itself (switch or screenshot action).
    Picker(PickKind),
    /// Config `max_fps`; 0: auto.
    MaxFps(u32),
    Capture {
        key: crate::capture::Key,
        event: crate::capture::CaptureEvent,
    },
    /// Answer to `bind_shortcut`: wm holds the trigger or rejected it.
    ShortcutStatus {
        session: String,
        id: String,
        bound: bool,
    },
    /// A bound combo went down (`pressed`) or up; `time` in ms.
    ShortcutActivated {
        session: String,
        id: String,
        time: u32,
        pressed: bool,
    },
}

#[derive(Default)]
struct State {
    share: Option<WmShareV1>,
    /// Version of the bound `wm_share_v1`.
    share_version: u32,
    events: Vec<WmEvent>,
    /// Sessions, pools and topology feeds by capture key.
    captures: capture::Captures,
}

pub struct WmLink {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    /// The last flush hit a full socket buffer; flush again on writable.
    wants_write: bool,
}

impl WmLink {
    pub fn idle_inhibit(&mut self, handle: &str, enabled: bool) -> bool {
        if self.state.share_version < 3 {
            return false;
        }

        if let Some(share) = &self.state.share {
            share.set_idle_inhibit(handle.to_owned(), u32::from(enabled));
            self.flush();
            return true;
        }

        false
    }

    /// `None` when no compositor is reachable or it offers no `wm_share_v1`.
    pub fn connect() -> Option<Self> {
        let connection = Connection::connect_to_env().ok()?;
        let mut queue = connection.new_event_queue();
        let mut state = State::default();

        connection.display().get_registry(&queue.handle(), ());
        queue.roundtrip(&mut state).ok()?;
        state.share.as_ref()?;

        // wm answers the bind with its config; know it before serving calls.
        queue.roundtrip(&mut state).ok()?;

        Some(Self {
            connection,
            queue,
            state,
            wants_write: false,
        })
    }

    /// Tells wm the portal owns its D-Bus name; resets wm's respawn backoff.
    pub fn ready(&mut self) {
        if let Some(share) = &self.state.share {
            share.ready();
        }

        self.flush();
    }

    pub fn grant(&mut self, id: &str, app_key: &str, label: &str, persist_mode: u32) {
        if let Some(share) = &self.state.share {
            share.grant(id.into(), app_key.into(), label.into(), persist_mode);
        }

        self.flush();
    }

    pub fn grant_removed(&mut self, id: &str) {
        if let Some(share) = &self.state.share {
            share.grant_removed(id.into());
        }

        self.flush();
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn share(&self) -> Option<&WmShareV1> {
        self.state.share.as_ref()
    }

    /// Small control requests; a full socket buffer only delays them until
    /// the loop sees the fd writable and dispatches again.
    pub fn flush(&mut self) {
        self.wants_write = match self.connection.flush() {
            Err(WaylandError::Io(error)) => error.kind() == io::ErrorKind::WouldBlock,
            // Success, or wm is gone: the next read reports that.
            _ => false,
        };
    }

    pub fn wants_write(&self) -> bool {
        self.wants_write
    }

    /// Reads and dispatches on readiness. An error means wm is gone.
    pub fn dispatch(&mut self, events: &mut Vec<WmEvent>) -> io::Result<()> {
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(io::Error::other(error)),
            }
        }

        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(io::Error::other)?;

        self.flush();
        self.take_events(events);

        Ok(())
    }

    /// Moves events already parsed (by connect or dispatch) into `events`.
    pub fn take_events(&mut self, events: &mut Vec<WmEvent>) {
        events.append(&mut self.state.events);
    }
}

impl AsFd for WmLink {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self.connection.as_fd()
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
            && interface == "wm_share_v1"
        {
            let version = version.min(4);

            state.share = Some(registry.bind(name, version, queue, ()));
            state.share_version = version;
        }
    }
}

impl Dispatch<WmShareV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WmShareV1,
        event: wm_share_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wm_share_v1::Event::ScopeRequest { pid, desktop_id } => {
                state.events.push(WmEvent::Scope { pid, desktop_id })
            }
            wm_share_v1::Event::RevokeGrant { id } => state.events.push(WmEvent::Revoke { id }),
            wm_share_v1::Event::Config {
                remember, max_fps, ..
            } => {
                let ask = remember == WEnum::Value(wm_share_v1::Remember::Ask);

                state.events.push(WmEvent::Remember(ask));
                state.events.push(WmEvent::MaxFps(max_fps));
            }
            wm_share_v1::Event::ConsentRequest {
                id,
                exe,
                app_id,
                source_kind,
                source_label,
            } => state.events.push(WmEvent::Consent(ConsentRequest {
                object: id,
                exe,
                app_id,
                source_kind: u32::from(source_kind),
                label: source_label,
            })),
            wm_share_v1::Event::PickerRequest { kind, .. } => {
                let kind = match kind {
                    WEnum::Value(wm_share_v1::PickerKind::Switch) => PickKind::Switch,
                    _ => PickKind::Screenshot,
                };

                state.events.push(WmEvent::Picker(kind))
            }
            wm_share_v1::Event::ShortcutStatus { session, id, bound } => {
                state.events.push(WmEvent::ShortcutStatus {
                    session,
                    id,
                    bound: bound != 0,
                })
            }
            wm_share_v1::Event::ShortcutActivated {
                session,
                id,
                time,
                pressed,
            } => state.events.push(WmEvent::ShortcutActivated {
                session,
                id,
                time,
                pressed: pressed != 0,
            }),
            _ => {}
        }
    }

    event_created_child!(State, WmShareV1, [
        wm_share_v1::EVT_CONSENT_REQUEST_OPCODE => (WmShareConsentV1, ()),
    ]);
}

impl Dispatch<WmShareConsentV1, ()> for State {
    fn event(
        state: &mut Self,
        consent: &WmShareConsentV1,
        event: wm_share_consent_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wm_share_consent_v1::Event::Cancelled = event else {
            return;
        };

        state
            .events
            .push(WmEvent::ConsentCancelled(consent.clone()))
    }
}
