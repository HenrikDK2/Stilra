//! impl.portal ScreenCast calls as the frontend makes them.
use super::{
    Flow, OBJECT_PATH, PORTAL_NAME, PeerId, REQUEST, Response, SCREENCAST, SESSION, options, path,
    response, string,
};

use stilra_dbus::{Message, Value};

/// ScreenCast source type bit for monitors.
pub const MONITOR: u32 = 1;

/// The scripted pick most flows use: remember until revoked, one output.
pub const PICK_OUTPUT: &str = "2 output:HEADLESS-1";

/// One frontend session: its object paths and the app it belongs to.
pub struct Session {
    pub frontend: PeerId,
    pub handle: String,
    pub app_id: String,
    requests: u32,
    pub types: u32,
    pub cursor_mode: Option<u32>,
}

pub fn method(member: &str, body: Vec<Value>) -> Message {
    Message::call(PORTAL_NAME, OBJECT_PATH, SCREENCAST, member, body)
}

impl Session {
    pub fn new(frontend: PeerId, name: &str, app_id: &str) -> Self {
        Self {
            frontend,
            handle: format!("/org/freedesktop/portal/desktop/session/1_1/{name}"),
            app_id: app_id.into(),
            requests: 0,
            types: MONITOR,
            cursor_mode: None,
        }
    }

    /// A fresh Request object path for the next call.
    pub fn next_request(&mut self) -> String {
        self.requests += 1;

        format!(
            "{}_request{}",
            self.handle.replace("session", "request"),
            self.requests
        )
    }

    /// CreateSession as sent by this session's peer; the raw reply.
    pub fn create_reply(&mut self, flow: &mut Flow) -> Message {
        let request = self.next_request();
        let body = vec![
            path(&request),
            path(&self.handle),
            string(&self.app_id),
            options(vec![]),
        ];

        flow.call(self.frontend, method("CreateSession", body))
    }

    pub fn create(&mut self, flow: &mut Flow) -> Response {
        response(&self.create_reply(flow))
    }

    /// SelectSources with `persist_mode` and optional restore_data.
    pub fn select(&mut self, flow: &mut Flow, persist_mode: u32, restore: Option<Value>) -> u32 {
        let request = self.next_request();
        let mut choices = vec![
            ("types", Value::U32(self.types)),
            ("persist_mode", Value::U32(persist_mode)),
        ];

        if let Some(mode) = self.cursor_mode {
            choices.push(("cursor_mode", Value::U32(mode)));
        }

        if let Some(restore) = restore {
            choices.push(("restore_data", restore));
        }

        let body = vec![
            path(&request),
            path(&self.handle),
            string(&self.app_id),
            options(choices),
        ];

        response(&flow.call(self.frontend, method("SelectSources", body))).code
    }

    /// Sends Start without waiting; returns the Request path and call serial.
    pub fn send_start(&mut self, flow: &mut Flow) -> (String, u32) {
        let request = self.next_request();
        let body = vec![
            path(&request),
            path(&self.handle),
            string(&self.app_id),
            string(""),
            options(vec![]),
        ];
        let serial = flow.send(self.frontend, method("Start", body));

        (request, serial)
    }

    pub fn start(&mut self, flow: &mut Flow) -> Response {
        let (_, serial) = self.send_start(flow);

        response(&flow.reply_to(self.frontend, serial))
    }

    /// CreateSession, SelectSources, Start: the whole share request.
    pub fn share(
        &mut self,
        flow: &mut Flow,
        persist_mode: u32,
        restore: Option<Value>,
    ) -> Response {
        assert_eq!(self.create(flow).code, 0);
        assert_eq!(self.select(flow, persist_mode, restore), 0);
        self.start(flow)
    }

    /// Session.Close on this session; sends without waiting.
    pub fn send_close(&self, flow: &mut Flow) -> u32 {
        flow.send(
            self.frontend,
            Message::call(PORTAL_NAME, &self.handle, SESSION, "Close", vec![]),
        )
    }
}

/// Request.Close on a Request object; sends without waiting.
pub fn send_request_close(flow: &mut Flow, frontend: PeerId, request: &str) -> u32 {
    flow.send(
        frontend,
        Message::call(PORTAL_NAME, request, REQUEST, "Close", vec![]),
    )
}

/// Properties.Get on the portal object.
pub fn property(flow: &mut Flow, peer: PeerId, interface: &str, name: &str) -> Value {
    let get = Message::call(
        PORTAL_NAME,
        OBJECT_PATH,
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![string(interface), string(name)],
    );
    let reply = flow.call(peer, get);

    match reply.body.as_slice() {
        [Value::Variant(value)] => value.as_ref().clone(),
        body => panic!("Get {interface}.{name}: {:?} {body:?}", reply.error_name),
    }
}
