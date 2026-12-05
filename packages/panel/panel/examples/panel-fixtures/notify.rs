//! Notification sender fixture: posts three notifications once the panel owns the server name,
//! and reports what the panel does with them.
use crate::wire::*;
use crate::{Service, log};
use stilra_dbus::{Connection, Kind, Message, Type, Value};

const NAME: &str = "org.freedesktop.Notifications";
const OBJECT: &str = "/org/freedesktop/Notifications";
const URGENCY_CRITICAL: u8 = 2;

pub struct Notifier {
    sent: bool,
    name_check: Option<u32>,
}

/// (application, summary, body, actions, critical)
const MESSAGES: [(&str, &str, &str, &[&str], bool); 3] = [
    ("Mail", "New message", "From Ada: lunch at noon?", &[], false),
    (
        "Updates",
        "Updates available",
        "Three packages can be upgraded.",
        &["default", "Open", "inline-reply", "Reply"],
        false,
    ),
    ("Backup", "Backup failed", "The target disk is full.", &[], true),
];

impl Notifier {
    pub fn new() -> Self {
        Self {
            sent: false,
            name_check: None,
        }
    }

    fn send_all(&mut self, bus: &mut Connection) {
        if std::mem::replace(&mut self.sent, true) {
            return;
        }

        for (application, summary, body, actions, critical) in MESSAGES {
            let hints = if critical {
                vec![("urgency".to_string(), Value::Variant(Box::new(Value::Byte(URGENCY_CRITICAL))))]
            } else {
                vec![]
            };
            let hints = Value::Array(
                Type::parse("{sv}").unwrap().remove(0),
                hints
                    .into_iter()
                    .map(|(key, value)| Value::Entry(Box::new(string(&key)), Box::new(value)))
                    .collect(),
            );
            let call = Message::call(
                NAME,
                OBJECT,
                NAME,
                "Notify",
                vec![
                    string(application),
                    Value::U32(0),
                    string(""),
                    string(summary),
                    string(body),
                    strings(actions),
                    hints,
                    Value::I32(0),
                ],
            );

            bus.send(call).unwrap();
        }

        log("notify", "sent");
    }
}

impl Service for Notifier {
    fn label(&self) -> &'static str {
        "notify"
    }

    fn bus_name(&self) -> Option<&'static str> {
        None
    }

    fn system(&self) -> bool {
        false
    }

    fn start(&mut self, bus: &mut Connection) {
        bus.add_match(&format!("type='signal',interface='{NAME}'")).unwrap();
        bus.add_match(&format!(
            "type='signal',member='NameOwnerChanged',arg0='{NAME}'"
        ))
        .unwrap();
        self.name_check = bus
            .send(Message::bus("NameHasOwner", vec![string(NAME)]))
            .ok();
    }

    fn handle(&mut self, bus: &mut Connection, msg: &Message) {
        match (msg.kind, msg.member.as_deref(), msg.body.as_slice()) {
            (Kind::Return, _, [Value::Bool(true)]) if msg.reply_serial == self.name_check => {
                self.send_all(bus)
            }
            (Kind::Signal, Some("NameOwnerChanged"), [_, _, Value::String(owner)])
                if !owner.is_empty() =>
            {
                self.send_all(bus)
            }
            (Kind::Signal, Some("NotificationClosed"), [Value::U32(id), Value::U32(reason)]) => {
                log("notify", format_args!("closed {id} reason={reason}"))
            }
            (Kind::Signal, Some("ActionInvoked"), [Value::U32(id), Value::String(key)]) => {
                log("notify", format_args!("action {id} {key}"))
            }
            (Kind::Signal, Some("NotificationReplied"), [Value::U32(id), Value::String(text)]) => {
                log("notify", format_args!("reply {id} {text}"))
            }
            _ => {}
        }
    }
}
