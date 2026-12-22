//! A private WM socket that records ordinary requests and lets tests delay their verdicts.
use crate::compositor::wm::{WmEvent, WmLink, testing::from_connection};
use std::{collections::VecDeque, os::unix::net::UnixStream, sync::Arc};
use stilra_share_protocol::server::wm_share_v1::{self, WmShareV1};
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::shortcuts) enum Scope {
    Check,
    Global,
    Focused,
}

pub(in crate::shortcuts) struct Command {
    pub session: String,
    pub id: String,
    pub trigger: String,
    pub scope: Scope,
}

#[derive(Default)]
struct Server {
    object: Option<WmShareV1>,
    commands: Vec<Command>,
    pending: VecDeque<(String, String)>,
    unbound: Vec<String>,
}

impl GlobalDispatch<WmShareV1, ()> for Server {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<WmShareV1>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        state.object = Some(init.init(resource, ()));
    }
}

impl Dispatch<WmShareV1, ()> for Server {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &WmShareV1,
        request: wm_share_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let (session, id, trigger, scope) = match request {
            wm_share_v1::Request::CheckShortcut {
                session,
                id,
                trigger,
            } => (session, id, trigger, Scope::Check),
            wm_share_v1::Request::BindShortcut {
                session,
                id,
                trigger,
            } => (session, id, trigger, Scope::Global),
            wm_share_v1::Request::BindFocusedShortcut {
                session,
                id,
                trigger,
            } => (session, id, trigger, Scope::Focused),
            wm_share_v1::Request::UnbindShortcuts { session } => {
                state.unbound.push(session);
                return;
            }
            _ => return,
        };
        state.pending.push_back((session.clone(), id.clone()));
        state.commands.push(Command {
            session,
            id,
            trigger,
            scope,
        });
    }
}

pub(in crate::shortcuts) struct Wm {
    pub link: WmLink,
    display: Display<Server>,
    server: Server,
}

impl Wm {
    pub fn new(version: u32) -> Self {
        let display = Display::<Server>::new().unwrap();
        display
            .handle()
            .create_global::<Server, WmShareV1, _>(version, ());
        let (server, client) = UnixStream::pair().unwrap();
        client.set_nonblocking(true).unwrap();
        display
            .handle()
            .insert_client(server, Arc::new(()))
            .unwrap();
        let connection = wayland_client::Connection::from_socket(client).unwrap();
        let mut wm = Self {
            link: from_connection(connection),
            display,
            server: Server::default(),
        };
        assert!(wm.pump().is_empty());
        assert!(wm.pump().is_empty());
        assert!(wm.link.shortcuts_supported());
        assert_eq!(wm.link.focused_shortcuts_supported(), version >= 5);
        wm
    }

    pub fn pump(&mut self) -> Vec<WmEvent> {
        self.link.flush();
        self.display.dispatch_clients(&mut self.server).unwrap();
        self.display.flush_clients().unwrap();
        let mut events = Vec::new();
        self.link.dispatch(&mut events).unwrap();
        events
    }

    pub fn answer(&mut self, session: &str, id: &str, accepted: bool) {
        let next = self
            .server
            .pending
            .pop_front()
            .expect("a request awaiting its WM verdict");
        assert_eq!(next, (session.into(), id.into()), "WM verdict order");
        self.server.object.as_ref().unwrap().shortcut_status(
            session.into(),
            id.into(),
            accepted.into(),
        );
    }

    pub fn commands(&self) -> &[Command] {
        &self.server.commands
    }

    pub fn clears(&self, session: &str, id: &str) -> usize {
        self.commands()
            .iter()
            .filter(|command| {
                command.session == session
                    && command.id == id
                    && command.scope == Scope::Global
                    && command.trigger.is_empty()
            })
            .count()
    }

    pub fn unbound(&self) -> &[String] {
        &self.server.unbound
    }
}
