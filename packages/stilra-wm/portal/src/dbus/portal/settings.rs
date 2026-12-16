//! Session appearance and font defaults exposed to the desktop portal frontend.

use stilra_config::Theme;
use stilra_dbus::{Interface, MethodError, Type, Value};

pub(super) const NAME: &str = "org.freedesktop.impl.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const DESKTOP_INTERFACE: &str = "org.gnome.desktop.interface";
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
        (
            APPEARANCE,
            vec![
                ("color-scheme", Value::U32(scheme)),
                ("accent-color", Value::Struct(accent.into())),
            ],
        ),
        (
            DESKTOP_INTERFACE,
            // GTK accepts a nonempty portal response instead of its local defaults.
            // Font keys initialize its Xft options, including manual antialiasing.
            vec![
                ("font-antialiasing", Value::String("grayscale".into())),
                ("font-hinting", Value::String("slight".into())),
                // Output scaling comes from Wayland; this setting scales only text.
                ("text-scaling-factor", Value::Double(1.0)),
            ],
        ),
    ];
    let mut interface = Interface::default();
    interface.property("version", Value::U32(2), false);
    let readable = settings.clone();
    interface
        .method("Read", "ss", "v", move |call| {
            if let [Value::String(group), Value::String(key)] = call.body.as_slice()
                && let Some((_, values)) = readable.iter().find(|(name, _)| *name == group)
                && let Some((_, value)) = values.iter().find(|(name, _)| *name == key)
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

            if let [Value::Array(_, groups)] = call.body.as_slice() {
                for (namespace, values) in &settings {
                    if groups.is_empty()
                        || groups
                            .iter()
                            .any(|group| matches_namespace(group, namespace))
                    {
                        let values = Value::dict_sv(
                            values
                                .iter()
                                .map(|(key, value)| ((*key).into(), value.clone())),
                        );
                        entries.push(Value::Entry(
                            Box::new(Value::String((*namespace).into())),
                            Box::new(values),
                        ));
                    }
                }
            }

            Ok(vec![Value::Array((*entry_type).clone(), entries)])
        })
        .unwrap();

    interface
}

fn matches_namespace(group: &Value, namespace: &str) -> bool {
    let Value::String(group) = group else {
        return false;
    };

    group.is_empty()
        || group == namespace
        || group
            .strip_suffix('*')
            .is_some_and(|prefix| namespace.starts_with(prefix))
}

#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
