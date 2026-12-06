//! Session appearance exposed to the desktop portal frontend.

use stilra_config::Theme;
use stilra_dbus::{Interface, MethodError, Type, Value};

pub(super) const NAME: &str = "org.freedesktop.impl.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const PREFER_DARK: u32 = 1;
const PREFER_LIGHT: u32 = 2;

pub(super) fn interface(theme: &Theme) -> Interface {
    let scheme = if theme.prefers_dark() {
        PREFER_DARK
    } else {
        PREFER_LIGHT
    };
    let accent = [theme.accent.red, theme.accent.green, theme.accent.blue];
    let accent = accent.map(|channel| Value::Double(f64::from(channel) / 255.0));
    let settings = [
        ("color-scheme", Value::U32(scheme)),
        ("accent-color", Value::Struct(accent.into())),
    ];
    let mut interface = Interface::default();
    interface.property("version", Value::U32(2), false);
    let readable = settings.clone();
    interface
        .method("Read", "ss", "v", move |call| {
            if let [Value::String(group), Value::String(key)] = call.body.as_slice()
                && group == APPEARANCE
                && let Some((_, value)) = readable.iter().find(|(name, _)| *name == key)
            {
                return Ok(vec![Value::Variant(Box::new(value.clone()))]);
            }

            Err(MethodError {
                name: "org.freedesktop.portal.Error.NotFound".into(),
                message: "Setting not found".into(),
            })
        })
        .unwrap();
    let mut types = Type::parse("a{sa{sv}}").unwrap();
    let Type::Array(entry_type) = types.pop().unwrap() else {
        unreachable!();
    };

    interface
        .method("ReadAll", "as", "a{sa{sv}}", move |call| {
            let mut entries = Vec::new();

            if let [Value::Array(_, groups)] = call.body.as_slice()
                && (groups.is_empty() || groups.iter().any(matches_appearance))
            {
                let values = Value::dict_sv(
                    settings
                        .iter()
                        .map(|(key, value)| ((*key).into(), value.clone())),
                );
                entries.push(Value::Entry(
                    Box::new(Value::String(APPEARANCE.into())),
                    Box::new(values),
                ));
            }

            Ok(vec![Value::Array((*entry_type).clone(), entries)])
        })
        .unwrap();

    interface
}

fn matches_appearance(group: &Value) -> bool {
    let Value::String(group) = group else {
        return false;
    };

    group.is_empty()
        || group == APPEARANCE
        || group
            .strip_suffix('*')
            .is_some_and(|prefix| APPEARANCE.starts_with(prefix))
}
