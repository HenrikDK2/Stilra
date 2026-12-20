use super::*;
use crate::{Change, strings};
use std::time::Duration;

const ERROR_INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const ERROR_UNKNOWN_METHOD: &str = "org.freedesktop.DBus.Error.UnknownMethod";

const URGENCY_NORMAL: u8 = 1;
const URGENCY_CRITICAL: u8 = 2;

const CAPABILITIES: [&str; 4] = ["actions", "body", "body-markup", "icon-static"];
const SERVER_NAME: &str = "Stilra Notifications";
const SERVER_VENDOR: &str = "Stilra";
const SPEC_VERSION: &str = "1.3";

impl Notifications {
    fn notify(
        &mut self,
        call: &Message,
        changes: &mut Vec<Change>,
        signals: &mut Vec<Message>,
    ) -> Message {
        let [
            Value::String(app),
            Value::U32(replaces),
            Value::String(icon),
            Value::String(summary),
            Value::String(body),
            actions,
            hints,
            Value::I32(timeout),
        ] = call.body.as_slice()
        else {
            return invalid(call);
        };

        let Value::Array(actions_type, actions) = actions else {
            return invalid(call);
        };

        let Ok(hints) = hints.as_dict_sv() else {
            return invalid(call);
        };

        let has_odd_actions = actions.len() % 2 != 0;

        if actions_type.signature() != "s"
            || has_odd_actions
            || *timeout < crate::expiry::SERVER_DEFAULT
        {
            return invalid(call);
        }

        let owner = call.sender.clone().unwrap_or_default();

        let identity = match hints.get("desktop-entry") {
            Some(Value::String(entry)) if !entry.is_empty() => {
                entry.strip_suffix(".desktop").unwrap_or(entry)
            }
            _ => app,
        };

        if self.policy.exclude.iter().any(|entry| entry == identity) {
            if let Some(closed) = self.close_owned(*replaces, Some(&owner)) {
                signals.push(closed);
                self.history.retain(|item| item.id != *replaces);
                changes.push(Change::Notifications);
            }

            return call.reply(vec![Value::U32(self.allocate_id())]);
        }

        let (id, previous, removed_history) = self.reserve_notification(*replaces, &owner, signals);

        let urgency = match hints.get("urgency") {
            Some(Value::Byte(level @ 0..=URGENCY_CRITICAL)) => *level,
            _ => URGENCY_NORMAL,
        };

        let popup = !self.dnd && !self.privacy_held;
        let resident = matches!(hints.get("resident"), Some(Value::Bool(true)));
        let keeps = resident || matches!(hints.get("value"), Some(Value::I32(0..=100)));
        let (deadline, lifetime) = self.expiration(*timeout, urgency, popup, keeps);

        let files = crate::peers::names_path(&hints, icon) && self.peers.may_name_files(&owner);

        let sound = if self.policy.sound
            && popup
            && previous.is_none()
            && !self.policy.mute.iter().any(|entry| entry == identity)
            && !matches!(hints.get("suppress-sound"), Some(Value::Bool(true)))
        {
            crate::Sound::from_hints(&hints, files)
        } else {
            None
        };
        let (body, body_spans) = crate::formatted_body(body);
        let item = Notification {
            id,
            app: crate::bounded(app, 256),
            icon: crate::bounded(icon, 1024),
            summary: crate::bounded(summary, 512),
            body,
            body_spans,
            actions: parse_actions(actions),
            urgency,
            image: Image::from_hints(&hints, icon, files),
            progress: match hints.get("value") {
                Some(Value::I32(value @ 0..=100)) => Some(*value as u8),
                _ => None,
            },
            sound,
            resident,
            retention: if matches!(hints.get("transient"), Some(Value::Bool(true))) {
                Retention::Transient
            } else {
                Retention::History
            },
            owner,
            open: true,
            seen: Seen::Unread,
            popup,
            deadline,
            lifetime,
        };

        changes.push(if removed_history || item.retention == Retention::History {
            Change::Notifications
        } else {
            Change::Popup
        });
        self.history.insert(previous.unwrap_or(0), item);

        if popup {
            changes.push(Change::Deliver(id));
        }

        call.reply(vec![Value::U32(id)])
    }

    fn reserve_notification(
        &mut self,
        replaces: u32,
        owner: &str,
        signals: &mut Vec<Message>,
    ) -> (u32, Option<usize>, bool) {
        let previous = self
            .history
            .iter()
            .position(|item| item.id == replaces && item.open && item.owner == owner);
        // A new transient may still displace the oldest retained row at capacity.
        let displaced =
            previous.or_else(|| (self.history.len() == HISTORY_LIMIT).then_some(HISTORY_LIMIT - 1));
        let removed_history =
            displaced.is_some_and(|i| self.history[i].retention == Retention::History);
        let id = self.reserve_id(replaces, owner, signals);
        (id, previous, removed_history)
    }

    fn expiration(
        &self,
        timeout: i32,
        urgency: u8,
        popup: bool,
        keeps: bool,
    ) -> (Option<Instant>, Duration) {
        let delay_ms = self.policy.delay_ms(timeout, urgency, keeps);

        if delay_ms <= 0 {
            return (None, Duration::ZERO);
        }

        // A held stack uses the start of the hold as its clock. New arrivals
        // still get their full lifetime when the stack resumes.
        let start =
            if popup { self.held_since } else { None }.unwrap_or_else(stilra_sys::time::instant);
        let lifetime = Duration::from_millis(delay_ms as u64) / stilra_os::time::scale();
        (Some(start + lifetime), lifetime)
    }

    /// Answers one call on the notification object. Returns the reply (unless the
    /// caller asked for none) followed by any signals. Works without a bus, for fixtures.
    pub fn handle(&mut self, call: &Message, changes: &mut Vec<Change>) -> Vec<Message> {
        let mut signals = vec![];

        let reply = match (call.member.as_deref(), call.body.as_slice()) {
            (Some("GetCapabilities"), []) => {
                let mut capabilities = CAPABILITIES.to_vec();

                if self.policy.inline_reply {
                    capabilities.push("inline-reply");
                }

                if self.policy.sound {
                    capabilities.push("sound");
                }

                call.reply(vec![strings(&capabilities)])
            }
            (Some("GetServerInformation"), []) => call.reply(
                [
                    SERVER_NAME,
                    SERVER_VENDOR,
                    env!("CARGO_PKG_VERSION"),
                    SPEC_VERSION,
                ]
                .map(|text| Value::String(text.into()))
                .into(),
            ),
            (Some("CloseNotification"), [Value::U32(id)]) => {
                self.close_by_call(call, *id, changes, &mut signals)
            }
            (Some("Notify"), _) => self.notify(call, changes, &mut signals),
            (Some("GetCapabilities" | "GetServerInformation" | "CloseNotification"), _) => {
                invalid(call)
            }
            _ => call.error(ERROR_UNKNOWN_METHOD, "Unknown notification method"),
        };

        let wants_reply = call.flags & NO_REPLY_EXPECTED_FLAG == 0;

        if wants_reply {
            signals.insert(0, reply);
        }

        signals
    }

    fn close_by_call(
        &mut self,
        call: &Message,
        id: u32,
        changes: &mut Vec<Change>,
        signals: &mut Vec<Message>,
    ) -> Message {
        let Some(closed) = self.close_owned(id, call.sender.as_deref()) else {
            return call.error(ERROR_INVALID_ARGS, "Unknown notification ID");
        };

        signals.push(closed);
        changes.push(Change::Notifications);

        call.reply(vec![])
    }
}

/// Skip unsupported pairs. Truncating a key can invoke a different action.
fn parse_actions(values: &[Value]) -> Vec<Action> {
    values
        .as_chunks::<2>()
        .0
        .iter()
        .take(12)
        .filter_map(|pair| match pair {
            [Value::String(key), Value::String(label)] if key.len() <= 128 => Some(Action {
                key: key.clone(),
                label: crate::bounded(label, 256),
            }),
            _ => None,
        })
        .collect()
}

fn invalid(call: &Message) -> Message {
    call.error(ERROR_INVALID_ARGS, "Invalid notification arguments")
}

#[test]
fn toast_and_history_invoke_only_exact_supported_keys() {
    let key = "é".repeat(64);
    let first = format!("{key}1");
    let second = format!("{key}2");
    let mut call = Message::call(
        NAME,
        PATH,
        NAME,
        "Notify",
        vec![
            Value::String("fixture".into()),
            Value::U32(0),
            Value::String(String::new()),
            Value::String("Title".into()),
            Value::String(String::new()),
            strings(&[&first, "First", &second, "Second", &key, "Exact"]),
            Value::dict_sv([("resident".into(), Value::Bool(true))]),
            Value::I32(0),
        ],
    );
    call.sender = Some(":1.100".into());
    let mut server = Notifications::default();
    server.handle(&call, &mut vec![]);
    let history = Notifications::from_snapshot(&mut server.snapshot()).unwrap();
    let toast = server.toasts().next().unwrap();
    let id = toast.id;
    let keys = [toast, &history.history()[0]].map(|item| {
        assert_eq!(item.actions.len(), 1);
        let button = &item.actions[0];
        assert!(button.is_button());
        assert_eq!(button.label, "Exact");
        button.key.clone()
    });
    for rejected in [first, second] {
        assert!(server.action(id, &rejected, None).is_empty());
    }
    for accepted in keys {
        let messages = server.action(id, &accepted, None);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].destination, call.sender);
        assert_eq!(messages[0].member.as_deref(), Some("ActionInvoked"));
        assert!(
            matches!(messages[0].body.as_slice(), [Value::U32(sent), Value::String(name)] if *sent == id && name == &key)
        );
    }
}

#[test]
fn transient_delivery_changes_history_only_on_eviction_or_retention_change() {
    let mut state = Notifications::default();
    let mut notify = |replaces: u32, transient: bool, persistent: bool| {
        let mut call = Message::call(
            NAME,
            PATH,
            NAME,
            "Notify",
            vec![
                Value::String("app".into()),
                Value::U32(replaces),
                Value::String(String::new()),
                Value::String("title".into()),
                Value::String(String::new()),
                strings(&[]),
                Value::dict_sv([("transient".into(), Value::Bool(transient))]),
                Value::I32(0),
            ],
        );
        call.sender = Some(":1.5".into());
        let mut changes = vec![];
        state.handle(&call, &mut changes);
        let id = state.history[0].id;
        assert!(changes.contains(&Change::Deliver(id)));
        assert_eq!(changes.contains(&Change::Notifications), persistent);
        id
    };
    let id = notify(0, true, false);
    assert_eq!(notify(id, true, false), id);
    notify(id, false, true);
    notify(id, true, true);
    for _ in 1..HISTORY_LIMIT {
        notify(0, false, true);
    }
    notify(0, true, false);
    notify(0, true, true);
}
