use stilra_dbus::{Message, Type, Value};

use super::App;

impl App {
    pub(super) fn notify_network_error(&self, message: &str) {
        let Some(link) = &self.network.service else {
            return;
        };
        let result = link
            .start()
            .and_then(|()| link.command(|_, bus| bus.send(notification(message)).map(drop)));
        if let Err(error) = result {
            stilra_log::debug!(
                "network",
                request = self.network.token,
                error_kind = error.kind(),
                "desktop notification unavailable; error remains in Files"
            );
        }
    }
}

fn notification(message: &str) -> Message {
    let body: String = message
        .chars()
        .filter(|character| !character.is_control())
        .take(512)
        .collect();
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let mut call = Message::call(
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        vec![
            Value::String("Files".into()),
            Value::U32(0),
            Value::String("dialog-error".into()),
            Value::String("Network connection failed".into()),
            Value::String(body),
            Value::Array(Type::Basic('s'), Vec::new()),
            Value::dict_sv([
                ("desktop-entry".into(), Value::String("files".into())),
                ("urgency".into(), Value::Byte(1)),
            ]),
            Value::I32(-1),
        ],
    );
    call.flags = 1;
    call
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_notice_matches_the_desktop_notification_wire_contract() {
        let call = notification("Access denied. Check the account and share permissions.");
        assert_eq!(
            call.body
                .iter()
                .map(|value| value.ty().signature())
                .collect::<String>(),
            "susssasa{sv}i"
        );
        assert_eq!(call.flags & 1, 1);
        assert_eq!(call.body[7], Value::I32(-1));
    }

    #[test]
    fn notification_text_is_bounded_and_cannot_add_markup() {
        let call = notification(&format!("<b>Retry & check</b>\n{}", "é".repeat(600)));
        let Value::String(body) = &call.body[4] else {
            panic!("notification body");
        };
        assert!(body.starts_with("&lt;b&gt;Retry &amp; check&lt;/b&gt;"));
        assert!(!body.contains(['<', '>', '\n']));
        assert_eq!(body.chars().filter(|&value| value == 'é').count(), 492);
    }
}
