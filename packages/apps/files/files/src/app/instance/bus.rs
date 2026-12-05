use std::{cell::RefCell, collections::VecDeque, io, os::fd::AsFd, rc::Rc, sync::Arc};

use stilra_dbus::{
    BusSource, Connection, DO_NOT_QUEUE, Interface, Kind, Message, MethodError, ObjectServer,
    OwnedName, Ownership, Type, Value, own_name,
};

use stilra_os::file_uri;
use stilra_sys::event::{Poll, Timer};

use super::{BUS, STARTUP_DEADLINE, WindowRequest, request::Action};

const NAME: &str = "org.freedesktop.FileManager1";
const PATH: &str = "/org/freedesktop/FileManager1";
const SHOW_FOLDERS: &str = "ShowFolders";
const STARTUP_TIMEOUT_NS: u64 = 2_000_000_000;

pub(super) enum Startup {
    ExistingInstance,
    Local(Option<Box<Service>>),
}

pub(super) struct Service {
    source: BusSource,
    name: OwnedName,
    objects: ObjectServer,
    requests: Rc<RefCell<VecDeque<WindowRequest>>>,
}

pub(super) fn start(poll: &Arc<Poll>, first: Option<&WindowRequest>) -> io::Result<Startup> {
    let mut connection = if first.is_some() {
        match Connection::session() {
            Ok(connection) => connection,
            Err(_) => return Ok(Startup::Local(None)),
        }
    } else {
        Connection::session_activation()?
    };

    let name = own_name(&mut connection, NAME, DO_NOT_QUEUE)?;
    let source = BusSource::new(connection, poll.clone(), BUS)?;
    let mut service = Service::new(source, name)?;
    let timer = Timer::new()?;
    poll.watch(timer.as_fd(), STARTUP_DEADLINE)?;
    timer.set(STARTUP_TIMEOUT_NS)?;
    let mut forwarding = None;

    while poll.wait()? == BUS {
        let mut outcome = None;
        let mut reply = None;
        service.dispatch_with(|ownership, message| {
            outcome = ownership.or(outcome.take());

            if forwarding.is_some() && message.reply_serial == forwarding {
                reply = Some(forward_result(message));
            }
        })?;

        if let Some(result) = reply {
            result?;
            return Ok(Startup::ExistingInstance);
        }

        match outcome {
            Some(Ownership::Acquired) => return Ok(Startup::Local(Some(Box::new(service)))),
            Some(Ownership::Denied) => {
                let Some(first) = first else {
                    return Ok(Startup::ExistingInstance);
                };

                forwarding = Some(service.source.send(folder_call(first))?);
            }
            Some(Ownership::Lost) => return Err(io::Error::other("FileManager1 name lost")),
            None => {}
        }
    }

    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "FileManager1 startup timed out",
    ))
}

fn folder_call(request: &WindowRequest) -> Message {
    let uri = format!("file://{}", file_uri::encode_path(&request.directory));
    Message::call(
        NAME,
        PATH,
        NAME,
        SHOW_FOLDERS,
        vec![
            Value::Array(Value::String(String::new()).ty(), vec![Value::String(uri)]),
            Value::String(String::new()),
        ],
    )
}

fn forward_result(reply: &Message) -> io::Result<()> {
    if reply.kind == Kind::Return {
        Ok(())
    } else {
        let error = match reply.body.as_slice() {
            [Value::String(message)] => message,
            _ => reply
                .error_name
                .as_deref()
                .unwrap_or("FileManager1 call failed"),
        };

        Err(io::Error::other(error.to_owned()))
    }
}

impl Service {
    fn new(source: BusSource, name: OwnedName) -> io::Result<Self> {
        let requests = Rc::new(RefCell::new(VecDeque::new()));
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

        Ok(Self {
            source,
            name,
            objects,
            requests,
        })
    }

    pub(super) fn dispatch(&mut self) -> io::Result<()> {
        let mut lost = false;
        self.dispatch_with(|ownership, _| lost |= ownership == Some(Ownership::Lost))?;

        if lost {
            return Err(io::Error::other("FileManager1 name lost"));
        }

        Ok(())
    }

    fn dispatch_with(
        &mut self,
        mut observe: impl FnMut(Option<Ownership>, &Message),
    ) -> io::Result<()> {
        self.source.dispatch(|connection, message| {
            observe(self.name.handle(&message), &message);

            if self.name.owned() {
                for reply in self.objects.dispatch(&message) {
                    connection.send(reply)?;
                }
            }

            Ok(())
        })
    }

    pub(super) fn take_requests(&self) -> VecDeque<WindowRequest> {
        self.requests.take()
    }
}

fn invalid_uri() -> MethodError {
    MethodError {
        name: "org.freedesktop.DBus.Error.InvalidArgs".into(),
        message: "Expected local file URIs".into(),
    }
}
