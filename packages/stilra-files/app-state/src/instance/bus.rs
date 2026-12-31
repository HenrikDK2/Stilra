use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    io,
    rc::Rc,
    sync::Arc,
};

use stilra_dbus::{
    Interface, Message, MethodError, ObjectServer, SessionInstance, SessionLaunch, Type, Value,
};

use stilra_file_uri as file_uri;
use stilra_sys::event::Poll;

use super::{BUS, STARTUP_DEADLINE, WindowRequest, request::Action};

const NAME: &str = "org.freedesktop.FileManager1";
const STANDALONE_NAME: &str = "org.stilra.Files";
const PATH: &str = "/org/freedesktop/FileManager1";
const SHOW_FOLDERS: &str = "ShowFolders";

/// Maximum concurrent file manager windows owned by one instance.
pub const MAX_OPEN_WINDOWS: usize = 32;
/// Maximum queued window-open requests waiting to be serviced.
pub const MAX_PENDING_REQUESTS: usize = 32;
/// Maximum URIs accepted in a single FileManager1 D-Bus method call.
pub const MAX_URIS_PER_CALL: usize = 64;

pub enum Startup {
    ExistingInstance,
    Local(Option<Service>),
}

pub struct Service {
    instance: Box<SessionInstance>,
    requests: Rc<RefCell<VecDeque<WindowRequest>>>,
}

pub fn start(
    poll: &Arc<Poll>,
    first: Option<&WindowRequest>,
    open_windows: Rc<Cell<usize>>,
) -> io::Result<Startup> {
    let name = if stilra_log::in_session() {
        NAME
    } else {
        STANDALONE_NAME
    };

    let requests = Rc::new(RefCell::new(VecDeque::new()));
    let launch = SessionInstance::start(
        poll,
        BUS,
        STARTUP_DEADLINE,
        name,
        || request_server(&requests, &open_windows),
        first.map(|request| move || folder_call(name, request)),
    )?;

    Ok(match launch {
        SessionLaunch::Primary(instance) => Startup::Local(Some(Service { instance, requests })),
        SessionLaunch::Forwarded => Startup::ExistingInstance,
        SessionLaunch::NoSessionBus => Startup::Local(None),
    })
}

fn folder_call(destination: &str, request: &WindowRequest) -> Message {
    let uri = file_uri::encode(&request.directory);
    Message::call(
        destination,
        PATH,
        NAME,
        SHOW_FOLDERS,
        vec![
            Value::Array(Value::String(String::new()).ty(), vec![Value::String(uri)]),
            Value::String(String::new()),
        ],
    )
}

impl Service {
    pub fn dispatch(&mut self) -> io::Result<()> {
        self.instance.dispatch()
    }

    pub fn take_requests(&self) -> VecDeque<WindowRequest> {
        self.requests.take()
    }
}

fn request_server(
    requests: &Rc<RefCell<VecDeque<WindowRequest>>>,
    open_windows: &Rc<Cell<usize>>,
) -> io::Result<ObjectServer> {
    let mut interface = Interface::default();

    for (method, action) in [
        (SHOW_FOLDERS, Action::Folders),
        ("ShowItems", Action::Items),
        ("ShowItemProperties", Action::Properties),
    ] {
        let requests = requests.clone();
        let open_windows = open_windows.clone();
        interface.method(method, "ass", "", move |call| {
            enqueue_request(action, &call.body, &requests, open_windows.get())
        })?;
    }

    let mut objects = ObjectServer::default();
    objects.export(PATH, NAME, interface);

    Ok(objects)
}

fn enqueue_request(
    action: Action,
    body: &[Value],
    requests: &RefCell<VecDeque<WindowRequest>>,
    open_windows: usize,
) -> Result<Vec<Value>, MethodError> {
    let [Value::Array(Type::Basic(_), values), Value::String(_)] = body else {
        return Err(invalid_uri());
    };
    if values.len() > MAX_URIS_PER_CALL {
        return Err(too_many_requests());
    }

    let paths = values
        .iter()
        .map(|value| match value {
            Value::String(uri) => file_uri::decode(uri).ok_or_else(invalid_uri),
            _ => Err(invalid_uri()),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let new_windows = action.windows(paths);
    let mut queue = requests.borrow_mut();
    let pending = queue.len();

    if pending.saturating_add(new_windows.len()) > MAX_PENDING_REQUESTS
        || open_windows
            .saturating_add(pending)
            .saturating_add(new_windows.len())
            > MAX_OPEN_WINDOWS
    {
        return Err(too_many_requests());
    }

    queue.extend(new_windows);
    Ok(vec![])
}

fn invalid_uri() -> MethodError {
    MethodError {
        name: "org.freedesktop.DBus.Error.InvalidArgs".into(),
        message: "Expected local file URIs".into(),
    }
}

fn too_many_requests() -> MethodError {
    MethodError {
        name: "org.freedesktop.DBus.Error.LimitsExceeded".into(),
        message: "Too many open or pending file manager windows".into(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

    use super::*;

    fn call_body(uris: impl IntoIterator<Item = String>) -> Vec<Value> {
        vec![
            Value::Array(
                Value::String(String::new()).ty(),
                uris.into_iter().map(Value::String).collect(),
            ),
            Value::String(String::new()),
        ]
    }

    #[test]
    fn rejects_invalid_and_oversized_uri_lists_without_mutating_queue() {
        let queue = RefCell::new(VecDeque::new());

        let err = enqueue_request(
            Action::Folders,
            &call_body(["http://example.com".into()]),
            &queue,
            0,
        )
        .unwrap_err();
        assert_eq!(err.name, "org.freedesktop.DBus.Error.InvalidArgs");
        assert!(queue.borrow().is_empty());

        let over_uris = (0..=MAX_URIS_PER_CALL).map(|i| format!("file:///tmp/dir-{i}"));
        let err = enqueue_request(Action::Folders, &call_body(over_uris), &queue, 0).unwrap_err();
        assert_eq!(err.name, "org.freedesktop.DBus.Error.LimitsExceeded");
        assert!(queue.borrow().is_empty());
    }

    #[test]
    fn show_items_selects_the_named_files_without_touching_the_disk() {
        let queue = RefCell::new(VecDeque::new());
        let uris = [
            "file:///nonexistent/My%20Downloads/a%20b.pdf",
            "file:///nonexistent/My%20Downloads/%FF.bin",
            "file:///nonexistent/other/c",
        ];

        let body = call_body(uris.map(String::from));
        assert!(enqueue_request(Action::Items, &body, &queue, 0).is_ok());

        let windows: Vec<_> = queue
            .borrow()
            .iter()
            .map(|window| (window.directory.clone(), window.names().to_vec()))
            .collect();
        let name = |bytes: &[u8]| OsString::from_vec(bytes.to_vec());
        assert_eq!(
            windows,
            [
                (
                    PathBuf::from("/nonexistent/My Downloads"),
                    vec![name(b"a b.pdf"), name(b"\xff.bin")]
                ),
                (PathBuf::from("/nonexistent/other"), vec![name(b"c")]),
            ]
        );
    }

    #[test]
    fn enforces_pending_queue_and_open_window_caps() {
        let queue = RefCell::new(VecDeque::new());
        let cap = MAX_PENDING_REQUESTS.min(MAX_OPEN_WINDOWS);

        for i in 0..cap {
            assert!(
                enqueue_request(
                    Action::Folders,
                    &call_body([format!("file:///tmp/dir-{i}")]),
                    &queue,
                    0,
                )
                .is_ok()
            );
        }
        assert_eq!(queue.borrow().len(), cap);

        // Cap + 1 is rejected without altering existing queued requests.
        let err = enqueue_request(
            Action::Folders,
            &call_body(["file:///tmp/overflow".into()]),
            &queue,
            0,
        )
        .unwrap_err();
        assert_eq!(err.name, "org.freedesktop.DBus.Error.LimitsExceeded");
        assert_eq!(queue.borrow().len(), cap);

        // Existing open windows count against MAX_OPEN_WINDOWS.
        queue.borrow_mut().clear();
        let err = enqueue_request(
            Action::Folders,
            &call_body(["file:///tmp/extra".into()]),
            &queue,
            MAX_OPEN_WINDOWS,
        )
        .unwrap_err();
        assert_eq!(err.name, "org.freedesktop.DBus.Error.LimitsExceeded");
        assert!(queue.borrow().is_empty());
    }
}
