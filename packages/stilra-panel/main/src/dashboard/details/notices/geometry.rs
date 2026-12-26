use super::*;
use crate::dashboard::{
    details::Options,
    drawer::{CONTENT_WIDTH, Card},
    popup::Control,
};
use stilra_dbus::{Message, Type, Value};
use stilra_notifications::NAME;

#[test]
fn wrapped_actions_fit_inside_their_own_card() {
    let mut notifications = Notifications::default();
    for title in ["first", "second"] {
        let actions = Value::Array(
            Type::Basic('s'),
            ["inline-reply", "Reply", "go", &"wide".repeat(200)]
                .map(|s| Value::String(s.into()))
                .into(),
        );
        let mut call = Message::call(
            NAME,
            "/org/freedesktop/Notifications",
            NAME,
            "Notify",
            vec![
                Value::String("Mail".into()),
                Value::U32(0),
                Value::String(String::new()),
                Value::String(title.into()),
                Value::String("Body".into()),
                actions,
                Value::dict_sv([]),
                Value::I32(0),
            ],
        );
        call.sender = Some(":1.100".into());
        notifications.handle(&call, &mut vec![]);
    }

    let mut options = Options {
        control: Some(Control::Notifications),
        rows: rows(&notifications, &mut Text::hermetic(), |_| true),
        ..Default::default()
    };
    options.index_history();
    let card = Card::new(
        stilra_ui::Rect::new(0, 0, CONTENT_WIDTH, 600),
        &options,
        false,
    );
    let mut head = stilra_ui::Rect::default();
    let mut bottom = 0;
    let mut replies = 0;
    let mut actions = 0;
    for (i, rect) in card.rows(&options) {
        let row = &options.rows[i];
        match row.kind {
            Kind::Notice { .. } => {
                assert!(rect.y >= head.bottom());
                head = rect;
                bottom = rect.y + HEAD;
            }
            Kind::Button { .. } => {
                assert!(rect.y >= bottom && rect.bottom() <= head.bottom());
                assert!(rect.width > 0 && rect.x >= head.x && rect.right() <= head.right());
                if matches!(row.action, Some(Action::Notify(..))) {
                    actions += 1;
                }

                if matches!(row.action, Some(Action::Reply(_))) {
                    assert_eq!(actions, replies + 1);
                    replies += 1;
                }

                bottom = rect.bottom();
            }
            _ => {}
        }
    }

    assert_eq!((actions, replies), (2, 2));
}
