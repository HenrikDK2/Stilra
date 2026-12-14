use super::*;
use stilra_dbus::{Kind, Message, ObjectServer};

const OBJECT: &str = "/org/freedesktop/portal/desktop";
const DESTINATION: &str = "org.freedesktop.impl.portal.desktop.wm";
const DESKTOP: &str = "org.gnome.desktop.interface";

#[test]
fn gtk_read_all_includes_font_defaults() {
    let mut objects = ObjectServer::default();
    objects.export(OBJECT, NAME, interface(&Theme::default()));
    let call = Message::call(
        DESTINATION,
        OBJECT,
        NAME,
        "ReadAll",
        vec![Value::Array(
            Type::Basic('s'),
            vec![
                Value::String("org.gnome.*".into()),
                Value::String(APPEARANCE.into()),
            ],
        )],
    );
    let replies = objects.dispatch(&call);
    let [reply] = replies.as_slice() else {
        panic!("ReadAll replies: {replies:?}");
    };
    assert_eq!(reply.kind, Kind::Return, "ReadAll: {reply:?}");
    let [Value::Array(entry_type, namespaces)] = reply.body.as_slice() else {
        panic!("ReadAll body: {reply:?}");
    };
    assert_eq!(entry_type.signature(), "{sa{sv}}");
    let fonts = namespaces
        .iter()
        .find_map(|entry| {
            if let Value::Entry(namespace, values) = entry
                && namespace.as_ref() == &Value::String(DESKTOP.into())
            {
                Some(values.as_ref())
            } else {
                None
            }
        })
        .expect("GTK's ReadAll response lacks org.gnome.desktop.interface")
        .as_dict_sv()
        .expect("font settings have the a{sv} signature");
    assert_eq!(namespaces.len(), 2, "appearance and font namespaces");
    assert_eq!(fonts.len(), 3);

    for (key, value) in [
        ("font-antialiasing", Value::String("grayscale".into())),
        ("font-hinting", Value::String("slight".into())),
        ("text-scaling-factor", Value::Double(1.0)),
    ] {
        assert_eq!(fonts.get(key).copied(), Some(&value), "ReadAll {key}");
        let call = Message::call(
            DESTINATION,
            OBJECT,
            NAME,
            "Read",
            vec![Value::String(DESKTOP.into()), Value::String(key.into())],
        );
        let replies = objects.dispatch(&call);
        let [reply] = replies.as_slice() else {
            panic!("Read {key} replies: {replies:?}");
        };
        assert_eq!(reply.kind, Kind::Return, "Read {key}: {reply:?}");
        assert_eq!(
            reply.body,
            [Value::Variant(Box::new(value))],
            "Read {key} must agree with ReadAll"
        );
    }
}
