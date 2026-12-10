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

        let previous = self
            .history
            .iter()
            .position(|item| item.id == *replaces && item.open && item.owner == owner);
        let id = self.reserve_id(*replaces, &owner, signals);

        let urgency = match hints.get("urgency") {
            Some(Value::Byte(level @ 0..=URGENCY_CRITICAL)) => *level,
            _ => URGENCY_NORMAL,
        };

        let popup = !self.dnd && !self.privacy_held;
        let resident = matches!(hints.get("resident"), Some(Value::Bool(true)));
        let keeps = resident || matches!(hints.get("value"), Some(Value::I32(0..=100)));
        let deadline = self.expiration(*timeout, urgency, popup, keeps);

        let sound = if self.policy.sound
            && popup
            && previous.is_none()
            && !self.policy.mute.iter().any(|entry| entry == identity)
            && !matches!(hints.get("suppress-sound"), Some(Value::Bool(true)))
        {
            crate::Sound::from_hints(&hints)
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
            image: Image::from_hints(&hints, icon),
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
            lifetime: crate::expiry::lifetime(deadline),
        };

        self.history.insert(previous.unwrap_or(0), item);

        changes.push(Change::Notifications);

        if popup {
            changes.push(Change::Deliver(id));
        }

        call.reply(vec![Value::U32(id)])
    }

    fn expiration(&self, timeout: i32, urgency: u8, popup: bool, keeps: bool) -> Option<Instant> {
        let delay_ms = self.policy.delay_ms(timeout, urgency, keeps);

        (delay_ms > 0).then(|| {
            let start = if popup { self.held_since } else { None }
                .unwrap_or_else(stilra_sys::time::instant);
            start + Duration::from_millis(delay_ms as u64) / stilra_os::time::scale()
        })
    }

    /// Answers one call on the notification object. Returns the reply (unless the
    /// caller asked for none) followed by any signals.
    pub(crate) fn handle(&mut self, call: &Message, changes: &mut Vec<Change>) -> Vec<Message> {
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

/// Pairs the flat key, label list; ignores non-string entries.
fn parse_actions(values: &[Value]) -> Vec<Action> {
    values
        .as_chunks::<2>()
        .0
        .iter()
        .take(12)
        .filter_map(|pair| match pair {
            [Value::String(key), Value::String(label)] => Some(Action {
                key: crate::bounded(key, 128),
                label: crate::bounded(label, 256),
            }),
            _ => None,
        })
        .collect()
}

fn invalid(call: &Message) -> Message {
    call.error(ERROR_INVALID_ARGS, "Invalid notification arguments")
}
