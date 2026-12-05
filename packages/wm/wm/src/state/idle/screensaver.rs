//! Session-bus idle inhibitors, scoped to the peer that took them.

use std::{cell::RefCell, collections::HashMap, io, os::fd::AsFd, rc::Rc};

use stilra_dbus::{
    Connection, DO_NOT_QUEUE, Interface, Kind, MethodError, ObjectServer, OwnedName, Ownership,
    Value, own_name,
};

use stilra_sys::event::Poll;

const NAME: &str = "org.freedesktop.ScreenSaver";
pub(crate) const TOKEN: u64 = 1 << 58;

pub(crate) fn dispatch(service: &mut Option<ScreenSaver>, state: &mut crate::State, poll: &Poll) {
    if let Some(mut connected) = service.take() {
        state.idle.screensaver_inhibited = match connected.ready(poll) {
            Ok(inhibited) => {
                *service = Some(connected);
                inhibited
            }
            Err(_) => false,
        };
    }
}

#[derive(Default)]
struct Cookies {
    next: u32,
    owners: HashMap<u32, String>,
}

pub(crate) struct ScreenSaver {
    bus: Connection,
    name: OwnedName,
    objects: ObjectServer,
    cookies: Rc<RefCell<Cookies>>,
}

impl ScreenSaver {
    pub(crate) fn open(poll: &Poll) -> io::Result<Self> {
        let mut bus = Connection::session()?;
        bus.add_match(concat!(
            "type='signal',sender='org.freedesktop.DBus',",
            "interface='org.freedesktop.DBus',member='NameOwnerChanged',arg2=''",
        ))?;
        let name = own_name(&mut bus, NAME, DO_NOT_QUEUE)?;
        let cookies = Rc::new(RefCell::new(Cookies::default()));
        let mut objects = ObjectServer::default();

        for path in ["/ScreenSaver", "/org/freedesktop/ScreenSaver"] {
            objects.export(path, NAME, interface(&cookies)?);
        }

        poll.watch_service(bus.as_fd(), TOKEN, true, bus.wants_write(), false)?;

        Ok(Self {
            bus,
            name,
            objects,
            cookies,
        })
    }

    pub(crate) fn ready(&mut self, poll: &Poll) -> io::Result<bool> {
        let writing = self.bus.wants_write();
        self.bus.flush()?;

        for message in self.bus.poll_read()? {
            if matches!(
                self.name.handle(&message),
                Some(Ownership::Denied | Ownership::Lost)
            ) {
                return Err(io::Error::other("ScreenSaver bus name unavailable"));
            }

            if message.kind == Kind::Call && self.name.owned() {
                for reply in self.objects.dispatch(&message) {
                    self.bus.send(reply)?;
                }
            }

            if message.kind == Kind::Signal
                && message.sender.as_deref() == Some("org.freedesktop.DBus")
                && message.member.as_deref() == Some("NameOwnerChanged")
                && let [Value::String(name), _, Value::String(new)] = message.body.as_slice()
                && new.is_empty()
            {
                self.cookies
                    .borrow_mut()
                    .owners
                    .retain(|_, owner| owner != name);
            }
        }

        if writing != self.bus.wants_write() {
            poll.interest(self.bus.as_fd(), TOKEN, true, self.bus.wants_write())?;
        }

        Ok(!self.cookies.borrow().owners.is_empty())
    }
}

fn interface(cookies: &Rc<RefCell<Cookies>>) -> io::Result<Interface> {
    let mut interface = Interface::default();
    let acquire = Rc::clone(cookies);
    let release = Rc::clone(cookies);

    interface.method("Inhibit", "ss", "u", move |call| {
        let Some(sender) = &call.sender else {
            return Err(invalid_cookie());
        };

        let mut cookies = acquire.borrow_mut();

        loop {
            cookies.next = cookies.next.wrapping_add(1).max(1);
            let cookie = cookies.next;

            if let std::collections::hash_map::Entry::Vacant(slot) = cookies.owners.entry(cookie) {
                slot.insert(sender.clone());
                return Ok(vec![Value::U32(cookie)]);
            }
        }
    })?;
    interface.method("UnInhibit", "u", "", move |call| {
        let [Value::U32(cookie)] = call.body.as_slice() else {
            return Err(invalid_cookie());
        };

        let mut cookies = release.borrow_mut();

        if cookies
            .owners
            .get(cookie)
            .is_none_or(|owner| Some(owner) != call.sender.as_ref())
        {
            return Err(invalid_cookie());
        }

        cookies.owners.remove(cookie);
        Ok(Vec::new())
    })?;

    Ok(interface)
}

fn invalid_cookie() -> MethodError {
    MethodError {
        name: "org.freedesktop.DBus.Error.InvalidArgs".into(),
        message: "Invalid inhibitor cookie or owner".into(),
    }
}
