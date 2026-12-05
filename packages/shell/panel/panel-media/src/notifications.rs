use crate::image::Image;
use crate::{Change, strings};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use stilra_dbus::{Message, Value};

pub(crate) const NAME: &str = "org.freedesktop.Notifications";
pub(crate) const PATH: &str = "/org/freedesktop/Notifications";
/// D-Bus message flag: the caller does not want a reply.
pub(crate) const NO_REPLY_EXPECTED_FLAG: u8 = 1;
pub const HISTORY_LIMIT: usize = 100;

const ERROR_INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";
const ERROR_UNKNOWN_METHOD: &str = "org.freedesktop.DBus.Error.UnknownMethod";

const URGENCY_NORMAL: u8 = 1;
const URGENCY_CRITICAL: u8 = 2;

/// Timeout value that asks the server to choose.
const TIMEOUT_SERVER_DEFAULT: i32 = -1;
const DEFAULT_TIMEOUT_MS: i32 = 5000;

const CAPABILITIES: [&str; 4] = ["actions", "body", "inline-reply", "icon-static"];
const SERVER_NAME: &str = "panel";
const SERVER_VENDOR: &str = "wm";
const SPEC_VERSION: &str = "1.2";

/// `NotificationClosed` reason codes from the notification spec.
#[derive(Clone, Copy)]
pub(crate) enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    ClosedByCall = 3,
    Undefined = 4,
}

#[derive(Debug)]
pub struct Action {
    pub key: String,
    pub label: String,
}

/// One notification. `owner` is the sender's unique name and receives its signals.
#[derive(Debug)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<Action>,
    /// 0 low, 1 normal, 2 critical.
    pub urgency: u8,
    pub image: Option<Image>,
    /// When the popup expires; none for sticky or closed entries.
    pub deadline: Option<Instant>,
    pub open: bool,
    popup: bool,
    owner: String,
    /// Resident notifications stay open after an action is invoked.
    resident: bool,
}

/// Newest entries come first. Closed entries remain visible in history.
#[derive(Default)]
pub struct Notifications {
    pub(crate) available: bool,
    pub(crate) dnd: bool,
    history: VecDeque<Notification>,
    next_id: u32,
    held_since: Option<Instant>,
}

impl Notifications {
    pub fn available(&self) -> bool {
        self.available
    }

    pub fn dnd(&self) -> bool {
        self.dnd
    }

    pub fn history(&self) -> &VecDeque<Notification> {
        &self.history
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.history
            .iter()
            .filter_map(|item| self.running_deadline(item))
            .min()
    }

    pub fn toasts(&self) -> impl Iterator<Item = &Notification> {
        self.history
            .iter()
            .filter(|item| item.open && item.popup && !self.dnd && self.held_since.is_none())
    }

    pub(crate) fn running_deadline(&self, item: &Notification) -> Option<Instant> {
        item.deadline
            .filter(|_| !item.popup || self.held_since.is_none())
    }

    pub(crate) fn hold_toasts(&mut self, held: bool, now: Instant) {
        if held == self.held_since.is_some() {
            return;
        }

        if held {
            self.held_since = Some(now);
        } else if let Some(start) = self.held_since.take() {
            let elapsed = now.saturating_duration_since(start);

            for item in self.history.iter_mut().filter(|item| item.popup) {
                if let Some(deadline) = &mut item.deadline {
                    *deadline += elapsed;
                }
            }
        }
    }

    pub(crate) fn close(&mut self, id: u32, reason: CloseReason) -> Option<Message> {
        let item = self.history.iter_mut().find(|n| n.id == id && n.open)?;
        item.deadline = None;
        item.open = false;

        Some(signal(
            item,
            "NotificationClosed",
            Value::U32(reason as u32),
        ))
    }

    pub(crate) fn action(&mut self, id: u32, key: &str, reply: Option<&str>) -> Vec<Message> {
        let Some(notification) = self.history.iter().find(|notification| {
            notification.id == id
                && notification.open
                && notification.actions.iter().any(|action| action.key == key)
        }) else {
            return vec![];
        };

        let mut messages = vec![];

        if let Some(text) = reply {
            let arg = Value::String(text.into());
            messages.push(signal(notification, "NotificationReplied", arg));
        } else {
            let arg = Value::String(key.into());
            messages.push(signal(notification, "ActionInvoked", arg));
        }

        if !notification.resident
            && let Some(closed) = self.close(id, CloseReason::Dismissed)
        {
            messages.push(closed);
        }

        messages
    }

    /// Reuses the id of an open notification the sender replaces, else allocates one.
    /// A full history evicts its oldest entry and appends the close signal to `signals`.
    fn reserve_id(&mut self, replaces: u32, owner: &str, signals: &mut Vec<Message>) -> u32 {
        let replaced_index = self
            .history
            .iter()
            .position(|n| n.id == replaces && n.open && n.owner == owner);

        if let Some(index) = replaced_index {
            return self.history.remove(index).unwrap().id;
        }

        if self.history.len() == HISTORY_LIMIT {
            let oldest = self.history.back().unwrap().id;
            signals.extend(self.close(oldest, CloseReason::Undefined));
            self.history.pop_back();
        }

        self.allocate_id()
    }

    /// Next non-zero id not used by any history entry.
    fn allocate_id(&mut self) -> u32 {
        loop {
            self.next_id = self.next_id.wrapping_add(1).max(1);

            if !self.history.iter().any(|n| n.id == self.next_id) {
                return self.next_id;
            }
        }
    }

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

        if actions_type.signature() != "s" || has_odd_actions || *timeout < TIMEOUT_SERVER_DEFAULT {
            return invalid(call);
        }

        let owner = call.sender.clone().unwrap_or_default();
        let id = self.reserve_id(*replaces, &owner, signals);

        let urgency = match hints.get("urgency") {
            Some(Value::Byte(level @ 0..=URGENCY_CRITICAL)) => *level,
            _ => URGENCY_NORMAL,
        };

        let delay_ms = match *timeout {
            TIMEOUT_SERVER_DEFAULT if urgency == URGENCY_CRITICAL => 0,
            TIMEOUT_SERVER_DEFAULT => DEFAULT_TIMEOUT_MS,
            explicit => explicit,
        };

        let scale = stilra_os::time::scale();
        let popup = !self.dnd;
        let deadline = (delay_ms > 0).then(|| {
            let start = if popup { self.held_since } else { None }.unwrap_or_else(Instant::now);

            start + Duration::from_millis(delay_ms as u64) / scale
        });

        self.history.push_front(Notification {
            id,
            app: app.clone(),
            icon: icon.clone(),
            summary: summary.clone(),
            body: body.clone(),
            actions: parse_actions(actions),
            urgency,
            image: hints.get("image-data").and_then(|hint| Image::parse(hint)),
            resident: matches!(hints.get("resident"), Some(Value::Bool(true))),
            owner,
            open: true,
            popup,
            deadline,
        });

        changes.push(Change::Notifications);

        if popup {
            changes.push(Change::Popup(id));
        }

        call.reply(vec![Value::U32(id)])
    }

    /// Answers one call on the notification object. Returns the reply (unless the
    /// caller asked for none) followed by any signals.
    pub(crate) fn handle(&mut self, call: &Message, changes: &mut Vec<Change>) -> Vec<Message> {
        let mut signals = vec![];

        let reply = match (call.member.as_deref(), call.body.as_slice()) {
            (Some("GetCapabilities"), []) => call.reply(vec![strings(&CAPABILITIES)]),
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
        let Some(closed) = self.close(id, CloseReason::ClosedByCall) else {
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
        .filter_map(|pair| match pair {
            [Value::String(key), Value::String(label)] => Some(Action {
                key: key.clone(),
                label: label.clone(),
            }),
            _ => None,
        })
        .collect()
}

fn signal(item: &Notification, member: &str, arg: Value) -> Message {
    let mut msg = Message::signal(PATH, NAME, member, vec![Value::U32(item.id), arg]);
    msg.destination = Some(item.owner.clone());

    msg
}

fn invalid(call: &Message) -> Message {
    call.error(ERROR_INVALID_ARGS, "Invalid notification arguments")
}
