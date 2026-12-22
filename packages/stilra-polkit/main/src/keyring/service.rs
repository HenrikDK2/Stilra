//! `org.gnome.keyring.SystemPrompter`: the protocol side of the keyring prompter.
//!
//! gnome-keyring (and gcr) call `BeginPrompting`, then `PerformPrompt` with the
//! prompt properties and their half of the secret exchange; the prompter answers
//! through `PromptReady` on the caller's callback object.

use super::{caller, exchange::Exchange};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
};

use stilra_dbus::{Connection, Kind, Message, Proxy, Value, owner_changed_rule};
use zeroize::Zeroizing;

pub const NAME: &str = "org.gnome.keyring.SystemPrompter";
pub const PATH: &str = "/org/gnome/keyring/Prompter";
const PROMPTER: &str = "org.gnome.keyring.internal.Prompter";
const CALLBACK: &str = "org.gnome.keyring.internal.Prompter.Callback";
const DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";
const INVALID: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const FAILED: &str = "org.freedesktop.DBus.Error.Failed";

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub sender: String,
    pub path: String,
}

#[derive(Clone, Default)]
pub struct Props {
    pub title: String,
    pub message: String,
    pub description: String,
    pub warning: String,
    pub new_password: bool,
    pub continue_label: String,
    pub cancel_label: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    Password,
    Confirm,
}

pub struct Job {
    pub key: Key,
    pub kind: PromptKind,
    pub props: Props,
}

pub enum Answer {
    Password(Zeroizing<Vec<u8>>),
    Confirmed,
    Declined,
}

struct Session {
    exchange: Exchange,
    props: Props,
    /// A prompt is queued or showing; the client waits for its `PromptReady`.
    waiting: bool,
}

/// Callbacks one client may keep open, and refused peers remembered at once.
const MAX_SESSIONS: usize = 4;
const MAX_DENIED: usize = 64;

#[derive(Default)]
pub struct Service {
    sessions: HashMap<Key, Session>,
    /// Unique bus names already refused, so a hostile peer costs one lookup.
    denied: HashSet<String>,
    /// Senders whose departure is subscribed: the bus wakes this process for those names only,
    /// not for every client that joins or leaves the session bus.
    watched: HashSet<String>,
    pub jobs: VecDeque<Job>,
}

impl Props {
    fn merge(&mut self, update: &std::collections::BTreeMap<&str, &Value>) {
        let text = |value: &Value| match value {
            Value::String(text) => Some(text.clone()),
            _ => None,
        };

        for (key, value) in update {
            match (*key, *value) {
                ("title", value) => self.title = text(value).unwrap_or_default(),
                ("message", value) => self.message = text(value).unwrap_or_default(),
                ("description", value) => self.description = text(value).unwrap_or_default(),
                ("warning", value) => self.warning = text(value).unwrap_or_default(),
                ("continue-label", value) => self.continue_label = text(value).unwrap_or_default(),
                ("cancel-label", value) => self.cancel_label = text(value).unwrap_or_default(),
                ("password-new", Value::Bool(new)) => self.new_password = *new,
                _ => {}
            }
        }
    }
}

impl Service {
    /// Handle one incoming message. Return every callback stopped by it.
    pub fn handle(
        &mut self,
        bus: &mut Connection,
        call: Message,
        pending: &mut VecDeque<Message>,
    ) -> io::Result<Vec<Key>> {
        if call.kind == Kind::Signal {
            // Only the bus daemon may say a client left; any peer can emit the signal.
            if let [Value::String(name), Value::String(old), Value::String(new)] =
                call.body.as_slice()
                && new.is_empty()
                && call.member.as_deref() == Some("NameOwnerChanged")
                && call.sender.as_deref() == Some("org.freedesktop.DBus")
            {
                self.denied.remove(old);
                self.unwatch(bus, name)?;
                return Ok(self.forget_sender(name));
            }

            return Ok(Vec::new());
        }

        if call.kind != Kind::Call {
            return Ok(Vec::new());
        }

        if call.path.as_deref() != Some(PATH) || call.interface.as_deref() != Some(PROMPTER) {
            bus.send(call.error("org.freedesktop.DBus.Error.UnknownMethod", "Unknown method"))?;
            return Ok(Vec::new());
        }

        let Some(sender) = call.sender.clone() else {
            return Ok(Vec::new());
        };

        let member = call.member.clone().unwrap_or_default();

        // Only `BeginPrompting` verifies the peer, each time. Everything else needs a session
        // that verified `BeginPrompting` created for this very sender.
        let refused = if self.denied.contains(&sender) {
            true
        } else if member == "BeginPrompting" {
            self.watch(bus, &sender)?;

            let fresh = !caller::allowed(bus, &sender, pending)?;

            if fresh {
                stilra_log::warn!("keyring", "rejected prompter caller {sender}");
                self.deny(bus, &sender)?;
            }

            fresh
        } else {
            !self.sessions.keys().any(|key| key.sender == sender)
        };

        if refused {
            bus.send(call.error(DENIED, "Caller is not a keyring client"))?;
            return Ok(Vec::new());
        }

        match (member.as_str(), call.body.as_slice()) {
            ("BeginPrompting", [Value::Path(path)]) => {
                let key = Key {
                    sender,
                    path: path.clone(),
                };

                self.begin(bus, &call, key)?;
            }
            ("PerformPrompt", [Value::Path(path), ..]) => {
                let key = Key {
                    sender,
                    path: path.clone(),
                };

                self.perform(bus, &call, key)?;
            }
            ("StopPrompting", [Value::Path(path)]) => {
                let key = Key {
                    sender,
                    path: path.clone(),
                };

                bus.send(call.reply(vec![]))?;

                return Ok(self.stop(bus, key));
            }
            _ => {
                bus.send(call.error("org.freedesktop.DBus.Error.UnknownMethod", "Unknown method"))?;
            }
        }

        Ok(Vec::new())
    }

    fn begin(&mut self, bus: &mut Connection, call: &Message, key: Key) -> io::Result<()> {
        if self.sessions.contains_key(&key) {
            return bus
                .send(call.error(FAILED, "Already begun prompting for this prompt callback"))
                .map(drop);
        }

        let open = self
            .sessions
            .keys()
            .filter(|k| k.sender == key.sender)
            .count();

        if open >= MAX_SESSIONS {
            return bus
                .send(call.error(FAILED, "Too many open prompts"))
                .map(drop);
        }

        match Exchange::new() {
            Ok(exchange) => {
                let first = exchange.begin();
                self.sessions.insert(
                    key.clone(),
                    Session {
                        exchange,
                        props: Props::default(),
                        waiting: false,
                    },
                );
                bus.send(call.reply(vec![]))?;
                ready(bus, &key, "", &first)
            }
            Err(error) => bus.send(call.error(FAILED, &error.to_string())).map(drop),
        }
    }

    /// Subscribed before the caller lookup: a peer gone before the rule applies fails the lookup.
    fn watch(&mut self, bus: &mut Connection, sender: &str) -> io::Result<()> {
        if self.watched.insert(sender.to_owned()) {
            bus.add_match(&owner_changed_rule(sender))?;
        }

        Ok(())
    }

    fn deny(&mut self, bus: &mut Connection, sender: &str) -> io::Result<()> {
        if self.denied.len() >= MAX_DENIED {
            let names: Vec<_> = self.denied.drain().collect();

            for name in names {
                self.unwatch(bus, &name)?;
            }
        }

        self.denied.insert(sender.to_owned());

        Ok(())
    }

    fn unwatch(&mut self, bus: &mut Connection, name: &str) -> io::Result<()> {
        if self.watched.remove(name) {
            bus.remove_match(&owner_changed_rule(name))?;
        }

        Ok(())
    }

    fn perform(&mut self, bus: &mut Connection, call: &Message, key: Key) -> io::Result<()> {
        let [_, Value::String(kind), props, Value::String(text)] = call.body.as_slice() else {
            return bus.send(call.error(INVALID, "Invalid arguments")).map(drop);
        };

        let kind = match kind.as_str() {
            "password" => PromptKind::Password,
            "confirm" => PromptKind::Confirm,
            _ => {
                return bus
                    .send(call.error(INVALID, "Invalid type argument"))
                    .map(drop);
            }
        };

        let (Some(session), Ok(update)) = (self.sessions.get_mut(&key), props.as_dict_sv()) else {
            return bus
                .send(call.error(FAILED, "Not begun prompting for this callback"))
                .map(drop);
        };

        if session.waiting {
            return bus
                .send(call.error(FAILED, "Already performing a prompt for this callback"))
                .map(drop);
        }

        if session.exchange.receive(text).is_err() {
            return bus
                .send(call.error(INVALID, "Invalid secret exchange received"))
                .map(drop);
        }

        session.props.merge(&update);
        session.waiting = true;
        self.jobs.push_back(Job {
            key,
            kind,
            props: session.props.clone(),
        });

        bus.send(call.reply(vec![])).map(drop)
    }

    /// Deliver the user's answer for `job` through the secret exchange.
    pub fn answer(&mut self, bus: &mut Connection, job: &Job, answer: Answer) -> io::Result<()> {
        let Some(session) = self.sessions.get_mut(&job.key) else {
            return Ok(());
        };

        session.waiting = false;

        let (reply, secret) = match &answer {
            Answer::Password(secret) => ("yes", Some(&secret[..])),
            Answer::Confirmed => ("yes", None),
            Answer::Declined => ("no", None),
        };

        let text = session.exchange.send(secret)?;

        ready(bus, &job.key, reply, &text)
    }

    fn stop(&mut self, bus: &mut Connection, key: Key) -> Vec<Key> {
        self.jobs.retain(|job| job.key != key);

        if self.sessions.remove(&key).is_some() {
            let done = Message::call(&key.sender, &key.path, CALLBACK, "PromptDone", vec![]);
            let _ = bus.send(done);
            return vec![key];
        }

        Vec::new()
    }

    fn forget_sender(&mut self, name: &str) -> Vec<Key> {
        self.jobs.retain(|job| job.key.sender != name);
        let gone: Vec<_> = self
            .sessions
            .keys()
            .filter(|key| key.sender == name)
            .cloned()
            .collect();

        for key in &gone {
            self.sessions.remove(key);
        }

        gone
    }
}

fn ready(bus: &mut Connection, key: &Key, reply: &str, exchange: &str) -> io::Result<()> {
    let body = vec![
        Value::String(reply.into()),
        Value::dict_sv([]),
        Value::String(exchange.into()),
    ];

    bus.send(Proxy::new(&key.path, CALLBACK).call(&key.sender, "PromptReady", body))
        .map(drop)
}

#[cfg(test)]
mod tests;
