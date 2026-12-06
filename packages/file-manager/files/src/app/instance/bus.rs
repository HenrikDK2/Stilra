use std::{cell::RefCell, collections::VecDeque, io, rc::Rc, sync::Arc};

use stilra_dbus::{
    Interface, Message, MethodError, ObjectServer, SessionInstance, SessionLaunch, Type, Value,
};

use stilra_os::file_uri;
use stilra_sys::event::Poll;

use super::{BUS, STARTUP_DEADLINE, WindowRequest, request::Action};

const NAME: &str = "org.freedesktop.FileManager1";
const STANDALONE_NAME: &str = "org.stilra.Files";
const PATH: &str = "/org/freedesktop/FileManager1";
const SHOW_FOLDERS: &str = "ShowFolders";

pub(super) enum Startup {
    ExistingInstance,
    Local(Option<Service>),
}

pub(super) struct Service {
    instance: Box<SessionInstance>,
    requests: Rc<RefCell<VecDeque<WindowRequest>>>,
}

pub(super) fn start(poll: &Arc<Poll>, first: Option<&WindowRequest>) -> io::Result<Startup> {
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
        || request_server(&requests),
        first.map(|request| move || folder_call(name, request)),
    )?;

    Ok(match launch {
        SessionLaunch::Primary(instance) => Startup::Local(Some(Service { instance, requests })),
        SessionLaunch::Forwarded => Startup::ExistingInstance,
        SessionLaunch::NoSessionBus => Startup::Local(None),
    })
}

fn folder_call(destination: &str, request: &WindowRequest) -> Message {
    let uri = format!("file://{}", file_uri::encode_path(&request.directory));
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
    pub(super) fn dispatch(&mut self) -> io::Result<()> {
        self.instance.dispatch()
    }

    pub(super) fn take_requests(&self) -> VecDeque<WindowRequest> {
        self.requests.take()
    }
}

fn request_server(requests: &Rc<RefCell<VecDeque<WindowRequest>>>) -> io::Result<ObjectServer> {
    let mut interface = Interface::default();

    for (method, action) in [
        (SHOW_FOLDERS, Action::Folders),
        ("ShowItems", Action::Items),
        ("ShowItemProperties", Action::Properties),
    ] {
        let requests = requests.clone();
        interface.method(method, "ass", "", move |call| {
            let [Value::Array(Type::Basic(_), values), Value::String(_)] = call.body.as_slice()
            else {
                return Err(invalid_uri());
            };
            let paths = values
                .iter()
                .map(|value| match value {
                    Value::String(uri) => file_uri::decode(uri).ok_or_else(invalid_uri),
                    _ => Err(invalid_uri()),
                })
                .collect::<Result<Vec<_>, _>>()?;
            requests.borrow_mut().extend(action.windows(paths));
            Ok(vec![])
        })?;
    }

    let mut objects = ObjectServer::default();
    objects.export(PATH, NAME, interface);

    Ok(objects)
}

fn invalid_uri() -> MethodError {
    MethodError {
        name: "org.freedesktop.DBus.Error.InvalidArgs".into(),
        message: "Expected local file URIs".into(),
    }
}
