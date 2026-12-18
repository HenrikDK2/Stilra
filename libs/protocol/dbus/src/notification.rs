//! One-way `org.freedesktop.Notifications.Notify` calls: the session's desktop
//! notification daemon, as `notify-send` reaches it.
use crate::{Message, Type, Value};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// `NO_REPLY_EXPECTED`: nobody waits for the notification id.
const NO_REPLY: u8 = 1;
/// Characters of body text kept.
const MAX_BODY: usize = 512;

/// A failure notice from `app` (its `.desktop` id in `desktop_entry`):
/// error icon, normal urgency, default timeout, no reply. `body` is bounded
/// to 512 characters, loses control characters and cannot add markup.
pub fn error_notice(app: &str, desktop_entry: &str, summary: &str, body: &str) -> Message {
    let body: String = body
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_BODY)
        .collect();
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut call = Message::call(
        NAME,
        PATH,
        NAME,
        "Notify",
        vec![
            Value::String(app.into()),
            Value::U32(0),
            Value::String("dialog-error".into()),
            Value::String(summary.into()),
            Value::String(body),
            Value::Array(Type::Basic('s'), Vec::new()),
            Value::dict_sv([
                ("desktop-entry".into(), Value::String(desktop_entry.into())),
                ("urgency".into(), Value::Byte(1)),
            ]),
            Value::I32(-1),
        ],
    );
    call.flags = NO_REPLY;
    call
}

#[cfg(test)]
mod tests;
