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

const MAX_INHIBITS_PER_SENDER: usize = 32;
const MAX_INHIBITS_GLOBAL: usize = 256;

#[derive(Default)]
struct Cookies {
    next: u32,
    owners: HashMap<u32, String>,
    per_sender: HashMap<String, usize>,
}

impl Cookies {
    fn acquire(&mut self, sender: &str) -> Result<u32, MethodError> {
        if self.owners.len() >= MAX_INHIBITS_GLOBAL
            || self.per_sender.get(sender).copied().unwrap_or(0) >= MAX_INHIBITS_PER_SENDER
        {
            return Err(limit_exceeded());
        }

        loop {
            self.next = self.next.wrapping_add(1).max(1);
            let cookie = self.next;

            if let std::collections::hash_map::Entry::Vacant(slot) = self.owners.entry(cookie) {
                slot.insert(sender.to_owned());
                *self.per_sender.entry(sender.to_owned()).or_insert(0) += 1;
                return Ok(cookie);
            }
        }
    }

    fn release(&mut self, cookie: u32, sender: Option<&str>) -> Result<(), MethodError> {
        let Some(owner) = self.owners.get(&cookie) else {
            return Err(invalid_cookie());
        };

        if Some(owner.as_str()) != sender {
            return Err(invalid_cookie());
        }

        let owner = self.owners.remove(&cookie).expect("checked above");
        if let Some(count) = self.per_sender.get_mut(&owner) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.per_sender.remove(&owner);
            }
        }

        Ok(())
    }

    fn remove_owner(&mut self, name: &str) {
        self.per_sender.remove(name);
        self.owners.retain(|_, owner| owner != name);
    }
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
                self.cookies.borrow_mut().remove_owner(name);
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
        let Some(sender) = call.sender.as_deref() else {
            return Err(invalid_cookie());
        };

        let cookie = acquire.borrow_mut().acquire(sender)?;
        Ok(vec![Value::U32(cookie)])
    })?;
    interface.method("UnInhibit", "u", "", move |call| {
        let [Value::U32(cookie)] = call.body.as_slice() else {
            return Err(invalid_cookie());
        };

        release
            .borrow_mut()
            .release(*cookie, call.sender.as_deref())?;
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

fn limit_exceeded() -> MethodError {
    MethodError {
        name: "org.freedesktop.DBus.Error.LimitsExceeded".into(),
        message: "Inhibitor limit reached".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_sender_cap_rejects_overflow_and_disconnect_releases_slots() {
        let mut cookies = Cookies::default();
        let mut held = Vec::new();
        for _ in 0..MAX_INHIBITS_PER_SENDER {
            held.push(
                cookies
                    .acquire(":1.10")
                    .ok()
                    .expect("within per-sender cap"),
            );
        }
        assert_eq!(
            cookies.acquire(":1.10").unwrap_err().name,
            "org.freedesktop.DBus.Error.LimitsExceeded"
        );
        assert_eq!(cookies.owners.len(), MAX_INHIBITS_PER_SENDER);

        // Wrong owner cannot release another peer's cookie.
        assert!(cookies.release(held[0], Some(":1.99")).is_err());
        assert!(cookies.release(held[0], None).is_err());

        // Valid release frees one slot for the same sender.
        assert!(cookies.release(held[0], Some(":1.10")).is_ok());
        assert!(cookies.acquire(":1.10").is_ok());

        // Sender disconnect removes all its cookies and per-sender count.
        cookies.remove_owner(":1.10");
        assert!(cookies.owners.is_empty());
        assert!(!cookies.per_sender.contains_key(":1.10"));
        assert!(cookies.acquire(":1.10").is_ok());
    }

    #[test]
    fn global_cap_rejects_overflow_across_senders() {
        let mut cookies = Cookies::default();
        let senders = MAX_INHIBITS_GLOBAL / MAX_INHIBITS_PER_SENDER;
        for s in 0..senders {
            let name = format!(":1.{s}");
            for _ in 0..MAX_INHIBITS_PER_SENDER {
                assert!(cookies.acquire(&name).is_ok());
            }
        }
        assert_eq!(cookies.owners.len(), MAX_INHIBITS_GLOBAL);
        assert_eq!(
            cookies.acquire(":1.extra").unwrap_err().name,
            "org.freedesktop.DBus.Error.LimitsExceeded"
        );
    }
}
