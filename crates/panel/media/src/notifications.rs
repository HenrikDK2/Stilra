use crate::{Change, strings};
use shared_dbus::{Message, Value};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub(crate) const NAME: &str = "org.freedesktop.Notifications";
pub(crate) const PATH: &str = "/org/freedesktop/Notifications";
pub const HISTORY_LIMIT: usize = 100;

#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub alpha: bool,
    pub pixels: Vec<u8>,
}

impl Image {
    fn parse(value: &Value) -> Option<Self> {
        let Value::Struct(fields) = value else {
            return None;
        };
        let [
            Value::I32(w),
            Value::I32(h),
            Value::I32(stride),
            Value::Bool(alpha),
            Value::I32(8),
            Value::I32(channels),
            Value::Array(_, bytes),
        ] = fields.as_slice()
        else {
            return None;
        };
        if *w <= 0 || *h <= 0 || *channels != if *alpha { 4 } else { 3 } {
            return None;
        }
        let row = (*w as usize).checked_mul(*channels as usize)?;
        let stride = usize::try_from(*stride).ok()?;
        let size = stride.checked_mul(*h as usize - 1)?.checked_add(row)?;
        if stride < row || size > bytes.len() || bytes.len() > 4 * 1024 * 1024 {
            return None;
        }
        let pixels = bytes
            .iter()
            .map(|v| match v {
                Value::Byte(b) => Some(*b),
                _ => None,
            })
            .collect::<Option<_>>()?;
        Some(Self {
            width: *w as u32,
            height: *h as u32,
            stride,
            alpha: *alpha,
            pixels,
        })
    }
}

#[derive(Debug)]
pub struct Action {
    pub key: String,
    pub label: String,
}

#[derive(Debug)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<Action>,
    pub urgency: u8,
    pub image: Option<Image>,
    pub deadline: Option<Instant>,
    pub open: bool,
    owner: String,
    resident: bool,
}

/// Newest entries come first. Closed entries remain visible in history.
#[derive(Default)]
pub struct Notifications {
    pub(crate) available: bool,
    pub(crate) dnd: bool,
    history: VecDeque<Notification>,
    next_id: u32,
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
        self.history.iter().filter_map(|n| n.deadline).min()
    }

    pub(crate) fn close(&mut self, id: u32, reason: u32) -> Option<Message> {
        let item = self.history.iter_mut().find(|n| n.id == id && n.open)?;
        item.deadline = None;
        item.open = false;
        Some(signal(item, "NotificationClosed", Value::U32(reason)))
    }

    pub(crate) fn action(&mut self, id: u32, key: &str, reply: Option<&str>) -> Vec<Message> {
        let Some(n) = self
            .history
            .iter()
            .find(|n| n.id == id && n.open && n.actions.iter().any(|action| action.key == key))
        else {
            return vec![];
        };
        let mut messages = vec![];
        if let Some(text) = reply {
            messages.push(signal(n, "NotificationReplied", Value::String(text.into())));
        } else {
            messages.push(signal(n, "ActionInvoked", Value::String(key.into())));
        }
        if !n.resident
            && let Some(closed) = self.close(id, 2)
        {
            messages.push(closed)
        }
        messages
    }

    fn reserve_id(&mut self, replaces: u32, owner: &str, signals: &mut Vec<Message>) -> u32 {
        if let Some(index) = self
            .history
            .iter()
            .position(|n| n.id == replaces && n.open && n.owner == owner)
        {
            self.history.remove(index).unwrap().id
        } else {
            if self.history.len() == HISTORY_LIMIT {
                let oldest = self.history.back().unwrap().id;
                signals.extend(self.close(oldest, 4));
                self.history.pop_back();
            }
            loop {
                self.next_id = self.next_id.wrapping_add(1).max(1);
                if !self.history.iter().any(|n| n.id == self.next_id) {
                    break self.next_id;
                }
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
        let Value::Array(ty, actions) = actions else {
            return invalid(call);
        };
        let Ok(hints) = hints.as_dict_sv() else {
            return invalid(call);
        };
        if ty.signature() != "s" || actions.len() % 2 != 0 || *timeout < -1 {
            return invalid(call);
        }
        let actions = actions
            .as_chunks::<2>()
            .0
            .iter()
            .filter_map(|pair| match pair {
                [Value::String(k), Value::String(v)] => Some(Action {
                    key: k.clone(),
                    label: v.clone(),
                }),
                _ => None,
            })
            .collect();
        let owner = call.sender.as_deref().unwrap_or_default();
        let id = self.reserve_id(*replaces, owner, signals);
        let urgency = match hints.get("urgency") {
            Some(Value::Byte(v @ 0..=2)) => *v,
            _ => 1,
        };
        let delay = match timeout {
            -1 if urgency == 2 => 0,
            -1 => 5000,
            n => *n,
        };
        self.history.push_front(Notification {
            id,
            app: app.clone(),
            icon: icon.clone(),
            summary: summary.clone(),
            body: body.clone(),
            actions,
            urgency,
            image: hints.get("image-data").and_then(|v| Image::parse(v)),
            resident: matches!(hints.get("resident"), Some(Value::Bool(true))),
            owner: call.sender.clone().unwrap_or_default(),
            open: true,
            deadline: (delay > 0).then(|| Instant::now() + Duration::from_millis(delay as u64)),
        });
        changes.push(Change::Notifications);
        if !self.dnd {
            changes.push(Change::Popup(id))
        }
        call.reply(vec![Value::U32(id)])
    }

    pub(crate) fn handle(&mut self, call: &Message, changes: &mut Vec<Change>) -> Vec<Message> {
        let mut signals = vec![];
        let reply = match (call.member.as_deref(), call.body.as_slice()) {
            (Some("GetCapabilities"), []) => call.reply(vec![strings(&[
                "actions",
                "body",
                "inline-reply",
                "icon-static",
            ])]),
            (Some("GetServerInformation"), []) => call.reply(
                ["panel", "wm", env!("CARGO_PKG_VERSION"), "1.2"]
                    .map(|s| Value::String(s.into()))
                    .into(),
            ),
            (Some("CloseNotification"), [Value::U32(id)]) => {
                if let Some(closed) = self.close(*id, 3) {
                    signals.push(closed);
                    changes.push(Change::Notifications);
                    call.reply(vec![])
                } else {
                    call.error(
                        "org.freedesktop.DBus.Error.InvalidArgs",
                        "Unknown notification ID",
                    )
                }
            }
            (Some("Notify"), _) => self.notify(call, changes, &mut signals),
            (Some("GetCapabilities" | "GetServerInformation" | "CloseNotification"), _) => {
                invalid(call)
            }
            _ => call.error(
                "org.freedesktop.DBus.Error.UnknownMethod",
                "Unknown notification method",
            ),
        };
        if call.flags & 1 == 0 {
            signals.insert(0, reply)
        }
        signals
    }
}

fn signal(item: &Notification, member: &str, arg: Value) -> Message {
    let mut msg = Message::signal(PATH, NAME, member, vec![Value::U32(item.id), arg]);
    msg.destination = Some(item.owner.clone());
    msg
}

fn invalid(call: &Message) -> Message {
    call.error(
        "org.freedesktop.DBus.Error.InvalidArgs",
        "Invalid notification arguments",
    )
}
