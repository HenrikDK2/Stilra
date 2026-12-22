//! Session appearance and font defaults exposed to the desktop portal frontend.

use std::{io, path::Path};
use stilra_config::{Look, Theme};
use stilra_dbus::{Interface, MethodError, Type, Value};

pub(super) const NAME: &str = "org.freedesktop.impl.portal.Settings";
const APPEARANCE: &str = "org.freedesktop.appearance";
const DESKTOP_INTERFACE: &str = "org.gnome.desktop.interface";
const PREFER_DARK: u32 = 1;
const PREFER_LIGHT: u32 = 2;

pub(super) fn load() -> (Option<stilra_config::WatchedConfig>, Look) {
    let path = std::env::var_os("STILRA_CONFIG_FILE")
        .map(std::path::PathBuf::from)
        .or_else(stilra_config::default_path);
    let config = path
        .as_ref()
        .and_then(|path| match stilra_config::WatchedConfig::open(path) {
            Ok(watch) => Some(watch),
            Err(error) => {
                stilra_log::warn!("app", "wm-portal: cannot watch config: {error}");
                None
            }
        });
    let look = path
        .as_deref()
        .map_or_else(stilra_config::Look::default, stilra_config::Look::load_from);
    (config, look)
}

pub(super) fn read_look(path: &Path) -> io::Result<Look> {
    parse_look(&stilra_config::read_to_string(path)?)
}

fn parse_look(source: &str) -> io::Result<Look> {
    let mut valid = true;
    let balanced = stilra_config::visit_entries(source, |path, word| {
        if path == ["theme"] && word.setting().is_none() {
            valid = false;
        }
    });
    Theme::default().apply(stilra_config::block_settings(source, "theme"), |_, _| {
        valid = false
    });
    if !balanced || !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid portal appearance",
        ));
    }
    Ok(Look::parse(source))
}

fn appearance(theme: &Theme) -> [(&'static str, Value); 2] {
    let scheme = if theme.prefers_dark() {
        PREFER_DARK
    } else {
        PREFER_LIGHT
    };
    let accent = [theme.accent.red, theme.accent.green, theme.accent.blue];
    let accent = accent.map(|channel| Value::Double(f64::from(channel) / 255.0));
    [
        ("color-scheme", Value::U32(scheme)),
        ("accent-color", Value::Struct(accent.into())),
    ]
}

pub(super) fn changes(previous: &Theme, next: &Theme) -> Vec<stilra_dbus::Message> {
    appearance(previous)
        .into_iter()
        .zip(appearance(next))
        .filter(|((_, old), (_, new))| old != new)
        .map(|(_, (key, new))| {
            stilra_dbus::Message::signal(
                super::OBJECT_PATH,
                NAME,
                "SettingChanged",
                vec![
                    Value::String(APPEARANCE.into()),
                    Value::String(key.into()),
                    Value::Variant(Box::new(new)),
                ],
            )
        })
        .collect()
}

pub(super) fn interface(theme: &Theme) -> Interface {
    let settings = std::rc::Rc::new([
        (APPEARANCE, appearance(theme).to_vec()),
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
    ]);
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
        .expect("valid Read signatures");
    // One `{sa{sv}}` entry of the reply: a namespace and its settings.
    let dict = |value| Type::Entry(Box::new(Type::Basic('s')), Box::new(value));
    let namespace_type = dict(Type::Array(Box::new(dict(Type::Basic('v')))));

    interface
        .method("ReadAll", "as", "a{sa{sv}}", move |call| {
            let mut entries = Vec::new();

            if let [Value::Array(_, groups)] = call.body.as_slice() {
                for (namespace, values) in settings.iter() {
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

            Ok(vec![Value::Array(namespace_type.clone(), entries)])
        })
        .expect("valid ReadAll signatures");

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
