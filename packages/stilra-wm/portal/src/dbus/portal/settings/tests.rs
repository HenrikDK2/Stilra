#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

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

#[test]
fn changed_keys_match_the_new_settings_snapshot_only() {
    let old = Theme::default();
    let next = stilra_config::Look::parse("theme {\n popover = #ffffff\n accent = #0099cc\n}\n");
    let signals = changes(&old, &next.theme);
    assert_eq!(signals.len(), 2);
    assert!(changes(&next.theme, &next.theme).is_empty());
    let mut objects = ObjectServer::default();
    objects.export(OBJECT, NAME, interface(&next.theme));
    for signal in signals {
        assert_eq!(signal.member.as_deref(), Some("SettingChanged"));
        let call = Message::call(DESTINATION, OBJECT, NAME, "Read", signal.body[..2].to_vec());
        assert_eq!(objects.dispatch(&call)[0].body, signal.body[2..]);
    }
}

#[test]
fn invalid_appearance_never_produces_a_reload_snapshot() {
    for bad in [
        "theme {\n accent = nonsense\n}\n",
        "theme {\n accent = #ff0000\n",
        "theme {\n accent\n}\n",
    ] {
        assert!(parse_look(bad).is_err());
    }
}

#[test]
fn alternate_config_reloads_theme_and_picker_font_together() {
    let dir =
        stilra_os::file_tree::Stage::with_prefix(&std::env::temp_dir(), ".portal-look-").unwrap();
    let path = dir.path().join("custom");
    std::fs::write(
        &path,
        "theme {\n accent = #ff0000\n}\npanel {\n font = Custom\n}\n",
    )
    .unwrap();
    let look = read_look(&path).unwrap();
    assert_eq!(look.font, "Custom");
    assert_eq!(look.theme.accent, stilra_color::Rgba::opaque(255, 0, 0));
    let mut watch = stilra_config::WatchedConfig::open(&path).unwrap();
    let temp = dir.path().join("tmp");
    std::fs::write(&temp, "theme {\n accent = #00ff00\n}\n").unwrap();
    std::fs::rename(temp, &path).unwrap();
    let new = watch.on_ready(read_look).unwrap().unwrap().unwrap();
    assert_eq!(changes(&look.theme, &new.theme).len(), 1);
    assert_ne!(new.font, look.font);
}
