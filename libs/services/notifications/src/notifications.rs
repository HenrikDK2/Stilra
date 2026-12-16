use crate::image::Image;
use std::collections::VecDeque;
use std::time::Instant;
use stilra_dbus::{Message, Value};
#[path = "protocol.rs"]
mod protocol;
#[path = "snapshot.rs"]
mod snapshot;

pub const NAME: &str = "org.freedesktop.Notifications";
pub(crate) const PATH: &str = "/org/freedesktop/Notifications";
/// D-Bus message flag: the caller does not want a reply.
pub(crate) const NO_REPLY_EXPECTED_FLAG: u8 = 1;
pub const HISTORY_LIMIT: usize = 100;

/// `NotificationClosed` reason codes from the notification spec.
#[derive(Clone, Copy, PartialEq, Eq)]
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

impl Action {
    /// Whether surfaces render this action as a button.
    ///
    /// `default` is the body click and never a button; empty labels and labels that only
    /// echo the key or the generic verbs "default"/"activate" carry no human text.
    pub fn is_button(&self) -> bool {
        let label = self.label.trim();

        self.key != "default"
            && !label.is_empty()
            && label != self.key
            && !label.eq_ignore_ascii_case("default")
            && !label.eq_ignore_ascii_case("activate")
    }
}

/// One notification. `owner` is the sender's unique name and receives its signals.
#[derive(Debug)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    pub icon: String,
    pub summary: String,
    pub body: String,
    pub body_spans: Vec<crate::BodySpan>,
    pub actions: Vec<Action>,
    /// 0 low, 1 normal, 2 critical.
    pub urgency: u8,
    pub image: Option<Image>,
    pub progress: Option<u8>,
    pub sound: Option<crate::Sound>,
    /// When the popup expires; none for sticky or closed entries.
    pub deadline: Option<Instant>,
    /// Popup lifetime from arrival; zero when sticky.
    pub lifetime: std::time::Duration,
    pub open: bool,
    /// The user acted on or dismissed it. Handled entries stay in history but are not unread.
    seen: Seen,
    popup: bool,
    owner: String,
    /// Resident notifications stay open after an action is invoked.
    resident: bool,
    retention: Retention,
}

/// Whether the user acted on or dismissed a notification.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Seen {
    Unread,
    Handled,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Retention {
    History,
    Transient,
}

impl Notification {
    /// The user acted on or dismissed it. Handled entries stay in history but are not unread.
    pub fn handled(&self) -> bool {
        self.seen == Seen::Handled
    }

    /// Serialize only the formatting already accepted by the native parser.
    pub fn markup(&self) -> String {
        fn escape(destination: &mut String, text: &str) {
            for character in text.chars() {
                match character {
                    '&' => destination.push_str("&amp;"),
                    '<' => destination.push_str("&lt;"),
                    '>' => destination.push_str("&gt;"),
                    _ => destination.push(character),
                }
            }
        }

        let mut markup = String::new();
        let mut end = 0;

        for span in &self.body_spans {
            escape(&mut markup, &self.body[end..span.range.start]);

            if span.bold {
                markup.push_str("<b>");
            }

            if span.underline {
                markup.push_str("<u>");
            }

            escape(&mut markup, &self.body[span.range.clone()]);

            if span.underline {
                markup.push_str("</u>");
            }

            if span.bold {
                markup.push_str("</b>");
            }

            end = span.range.end;
        }

        escape(&mut markup, &self.body[end..]);

        markup
    }

    pub(crate) fn suppress_popup(&mut self) {
        self.popup = false;
    }
}

/// Newest entries come first. Closed entries remain visible in history.
#[derive(Default)]
pub struct Notifications {
    pub(crate) available: bool,
    pub(crate) dnd: bool,
    pub(crate) history: VecDeque<Notification>,
    next_id: u32,
    held_since: Option<Instant>,
    pub(crate) privacy_held: bool,
    pub(crate) policy: crate::Policy,
    pub(crate) peers: crate::Peers,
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
        self.active_popups().filter(|_| !self.privacy_held)
    }

    pub fn active_popups(&self) -> impl Iterator<Item = &Notification> {
        self.history
            .iter()
            .filter(|item| item.open && item.popup && !self.dnd)
    }

    /// Fraction of a timed popup's lifetime left at `now`; frozen while held.
    pub fn time_left(&self, item: &Notification, now: Instant) -> Option<f32> {
        let deadline = item.deadline?;
        let at = self.held_since.filter(|_| item.popup).unwrap_or(now);
        let left = deadline.saturating_duration_since(at).as_secs_f32();

        Some((left / item.lifetime.as_secs_f32().max(f32::EPSILON)).clamp(0.0, 1.0))
    }

    /// A timer is counting down: popups are visible, timed and not held.
    pub fn counting(&self) -> bool {
        self.held_since.is_none() && self.toasts().any(|item| item.deadline.is_some())
    }

    pub(crate) fn running_deadline(&self, item: &Notification) -> Option<Instant> {
        item.deadline
            .filter(|_| !item.popup || self.held_since.is_none())
    }

    pub(crate) fn hold_toasts(&mut self, privacy: bool, interactive: bool, now: Instant) {
        if privacy && !self.privacy_held {
            for item in &mut self.history {
                item.suppress_popup();
            }
        }

        self.privacy_held = privacy;
        let held = !privacy && interactive;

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

    fn close_owned(&mut self, id: u32, owner: Option<&str>) -> Option<Message> {
        self.history
            .iter()
            .find(|item| item.id == id && Some(item.owner.as_str()) == owner)?;
        self.close(id, CloseReason::ClosedByCall)
    }

    pub(crate) fn mark_read(&mut self, id: u32) -> Option<Message> {
        let signal = self.close(id, CloseReason::Dismissed);
        self.history.retain(|item| item.id != id);

        signal
    }

    pub(crate) fn close(&mut self, id: u32, reason: CloseReason) -> Option<Message> {
        let index = self
            .history
            .iter()
            .position(|item| item.id == id && item.open)?;
        let item = &mut self.history[index];
        item.deadline = None;
        item.open = false;

        if reason == CloseReason::Dismissed {
            item.seen = Seen::Handled;
        }

        item.actions.clear();
        item.image = None;
        item.sound = None;
        let message = signal(item, "NotificationClosed", Value::U32(reason as u32));

        if item.retention == Retention::Transient {
            self.history.remove(index);
        }

        Some(message)
    }

    pub(crate) fn action(&mut self, id: u32, key: &str, reply: Option<&str>) -> Vec<Message> {
        let Some(notification) = self.history.iter_mut().find(|notification| {
            notification.id == id
                && notification.open
                && notification.actions.iter().any(|action| action.key == key)
        }) else {
            return vec![];
        };

        notification.seen = Seen::Handled;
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

    pub(crate) fn activation_token(&self, id: u32, token: &str) -> Option<Message> {
        let item = self
            .history
            .iter()
            .find(|item| item.id == id && item.open)?;
        Some(signal(item, "ActivationToken", Value::String(token.into())))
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

            if self.history.back().is_some_and(|item| item.id == oldest) {
                self.history.pop_back();
            }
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
}

fn signal(item: &Notification, member: &str, arg: Value) -> Message {
    let mut msg = Message::signal(PATH, NAME, member, vec![Value::U32(item.id), arg]);
    msg.destination = Some(item.owner.clone());

    msg
}
