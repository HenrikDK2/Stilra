//! Session-bus idle inhibitors, scoped to the peer that took them.

use std::{cell::RefCell, collections::HashMap, io, os::fd::AsFd, rc::Rc};

use stilra_dbus::{
    Connection, DO_NOT_QUEUE, Interface, Kind, MethodError, ObjectServer, OwnedName, Ownership,
    Value, own_name,
};

use stilra_sys::event::Poll;

const NAME: &str = "org.freedesktop.ScreenSaver";
const NAME_OWNER_CHANGED_RULE: &str = concat!(
    "type='signal',sender='org.freedesktop.DBus',",
    "interface='org.freedesktop.DBus',member='NameOwnerChanged',arg2=''",
);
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

/// Tracks whether the `NameOwnerChanged` D-Bus match rule is active and
/// whether the bus daemon has confirmed `AddMatch` yet.
#[derive(Default)]
struct MatchState {
    subscribed: bool,
    match_serial: Option<u32>,
    match_confirmed: bool,
    owner_checks: HashMap<u32, String>,
}

impl MatchState {
    /// Returns `true` when `AddMatch` must be sent before recording a new cookie.
    fn needs_subscribe(&self) -> bool {
        !self.subscribed
    }

    /// Returns `true` while `AddMatch` has not yet been confirmed by the bus
    /// daemon, so callers must verify the inhibiting sender via `NameHasOwner`.
    fn needs_owner_check(&self) -> bool {
        !self.match_confirmed
    }

    fn mark_subscribing(&mut self, serial: u32) {
        self.subscribed = true;
        self.match_serial = Some(serial);
        self.match_confirmed = false;
    }

    fn handle_add_match_reply(&mut self, serial: u32) {
        if self.match_serial == Some(serial) {
            self.match_serial = None;
            self.match_confirmed = true;
        }
    }

    fn record_owner_check(&mut self, serial: u32, sender: &str) {
        self.owner_checks.insert(serial, sender.to_owned());
    }

    fn handle_owner_reply(&mut self, serial: u32, has_owner: bool, cookies: &mut Cookies) {
        if let Some(sender) = self.owner_checks.remove(&serial)
            && !has_owner
        {
            cookies.remove_owner(&sender);
        }
    }

    /// Returns `true` when `RemoveMatch` should be sent because no cookies remain.
    fn take_unsubscribe(&mut self, has_cookies: bool) -> bool {
        if self.subscribed && !has_cookies {
            self.subscribed = false;
            self.match_serial = None;
            self.match_confirmed = false;
            self.owner_checks.clear();
            true
        } else {
            false
        }
    }
}

pub(crate) struct ScreenSaver {
    bus: Connection,
    name: OwnedName,
    objects: ObjectServer,
    cookies: Rc<RefCell<Cookies>>,
    match_state: MatchState,
}

impl ScreenSaver {
    pub(crate) fn open(poll: &Poll) -> io::Result<Self> {
        let mut bus = Connection::session()?;
        // PERF: do not subscribe to NameOwnerChanged at startup; idle sessions
        // with no active inhibitors should receive 0 D-Bus peer-disconnect wakeups.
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
            match_state: MatchState::default(),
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

            if message.kind == Kind::Return
                && let Some(serial) = message.reply_serial
            {
                self.match_state.handle_add_match_reply(serial);
                if let [Value::Bool(has_owner)] = message.body.as_slice() {
                    self.match_state.handle_owner_reply(
                        serial,
                        *has_owner,
                        &mut self.cookies.borrow_mut(),
                    );
                }
            }

            if message.kind == Kind::Call && self.name.owned() {
                // PERF: subscribe to NameOwnerChanged *before* storing an inhibitor
                // cookie, and verify every Inhibit via NameHasOwner until AddMatch
                // is confirmed so no peer disconnecting in flight can leak a cookie.
                if message.member.as_deref() == Some("Inhibit") {
                    if self.match_state.needs_subscribe() {
                        let serial = self.bus.add_match(NAME_OWNER_CHANGED_RULE)?;
                        self.match_state.mark_subscribing(serial);
                    }
                    if self.match_state.needs_owner_check()
                        && let Some(sender) = message.sender.as_deref()
                    {
                        let serial = self.bus.send(stilra_dbus::Message::bus(
                            "NameHasOwner",
                            vec![Value::String(sender.into())],
                        ))?;
                        self.match_state.record_owner_check(serial, sender);
                    }
                }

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

        let has_cookies = !self.cookies.borrow().owners.is_empty();
        // PERF: remove the NameOwnerChanged match as soon as the last inhibitor clears.
        if self.match_state.take_unsubscribe(has_cookies) {
            self.bus.remove_match(NAME_OWNER_CHANGED_RULE)?;
        }

        if writing != self.bus.wants_write() {
            poll.interest(self.bus.as_fd(), TOKEN, true, self.bus.wants_write())?;
        }

        Ok(has_cookies)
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

    #[test]
    fn match_state_subscribes_only_while_cookies_active_and_clears_vanished_owner() {
        let mut state = MatchState::default();
        let mut cookies = Cookies::default();

        // Idle start: not subscribed, no unsubscribe needed.
        assert!(state.needs_subscribe());
        assert!(state.needs_owner_check());
        assert!(!state.take_unsubscribe(false));

        // First inhibit subscribes (AddMatch serial=10) before storing cookie and tracks NameHasOwner.
        state.mark_subscribing(10);
        assert!(!state.needs_subscribe());
        assert!(state.needs_owner_check());
        state.record_owner_check(42, ":1.55");
        let _c0 = cookies.acquire(":1.55").ok().unwrap();

        // Second peer inhibits while AddMatch (serial=10) is STILL in flight:
        // needs_owner_check() must remain true so the second peer is also verified.
        assert!(state.needs_owner_check());
        state.record_owner_check(43, ":1.56");
        let _c_second = cookies.acquire(":1.56").ok().unwrap();

        // Both peers vanished before AddMatch took effect: NameHasOwner=false clears both.
        state.handle_owner_reply(42, false, &mut cookies);
        state.handle_owner_reply(43, false, &mut cookies);
        assert!(cookies.owners.is_empty());
        assert!(state.take_unsubscribe(!cookies.owners.is_empty()));
        assert!(state.needs_subscribe());

        // Normal acquire + AddMatch confirmation stops further NameHasOwner checks;
        // release of last cookie unsubscribes.
        state.mark_subscribing(20);
        assert!(state.needs_owner_check());
        state.handle_add_match_reply(20);
        assert!(!state.needs_owner_check());

        let c1 = cookies.acquire(":1.60").ok().unwrap();
        let c2 = cookies.acquire(":1.60").ok().unwrap();
        assert!(cookies.release(c1, Some(":1.60")).is_ok());
        assert!(!state.take_unsubscribe(!cookies.owners.is_empty()));
        assert!(cookies.release(c2, Some(":1.60")).is_ok());
        assert!(state.take_unsubscribe(!cookies.owners.is_empty()));
        assert!(state.needs_subscribe());
        assert!(state.needs_owner_check());
    }
}
