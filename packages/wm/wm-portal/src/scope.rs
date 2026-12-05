//! App scopes: move a wm-launched app into `app-wm-<desktop id>-<random>.scope`
//! so the frontend derives its app id from the cgroup.
//!
//! xdg-desktop-portal 1.22 reads the caller's systemd user unit and matches
//! `^app-(?:[[:alnum:]]+\-)?(.+?)(?:\-[[:alnum:]]*)(?:\.scope|\.slice)$`, then
//! unescapes the id and requires `<id>.desktop` in its data dirs. It never
//! checks the id for a dot, so `discord` works. The launcher part `wm-` must be
//! present: without it, a dash inside the id would be taken as the launcher.
//! Dashes in the id are escaped (`\x2d`), so the lazy id group stops only at
//! the final `-<random>`.
use crate::{
    bus::{Awaiting, Bus},
    grants, systemd,
};

use std::io;
use stilra_dbus::{Type, Value};

const UNIT_NAME_MAX: usize = 255;
const RANDOM_BYTES: usize = 8;

/// systemd unit-name escaping (`systemd-escape` without `--path`): keep ASCII
/// alphanumerics, `:`, `_` and `.` (except a leading `.`), escape every other
/// byte as `\xNN`.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());

    for (index, byte) in text.bytes().enumerate() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(byte, b':' | b'_')
            || byte == b'.' && index > 0;

        if plain {
            escaped.push(char::from(byte));
        } else {
            escaped.push_str(&format!("\\x{byte:02x}"));
        }
    }

    escaped
}

/// Unit name for one launch, `None` when the id is empty or too long.
pub fn unit_name(desktop_id: &str, random: &str) -> Option<String> {
    if desktop_id.is_empty() {
        return None;
    }

    let name = format!("app-wm-{}-{random}.scope", escape(desktop_id));

    (name.len() <= UNIT_NAME_MAX).then_some(name)
}

/// StartTransientUnit for `pid`. Invalid ids are dropped silently.
pub fn request(bus: &mut Bus, pid: u32, desktop_id: &str) -> io::Result<()> {
    let random = grants::random_hex(RANDOM_BYTES)?;

    let Some(unit) = unit_name(desktop_id, &random) else {
        return Ok(());
    };

    let property = |name: &str, value: Value| {
        Value::Struct(vec![
            Value::String(name.into()),
            Value::Variant(Box::new(value)),
        ])
    };

    let property_type = Type::Struct(vec![Type::Basic('s'), Type::Basic('v')]);

    let properties = vec![
        property(
            "PIDs",
            Value::Array(Type::Basic('u'), vec![Value::U32(pid)]),
        ),
        property("CollectMode", Value::String("inactive-or-failed".into())),
    ];

    let auxiliary_type = Type::Struct(vec![
        Type::Basic('s'),
        Type::Array(Box::new(property_type.clone())),
    ]);

    let start = systemd::manager_call(
        "StartTransientUnit",
        vec![
            Value::String(unit.clone()),
            Value::String("fail".into()),
            Value::Array(property_type, properties),
            Value::Array(auxiliary_type, vec![]),
        ],
    );

    bus.call(start, Awaiting::Scope { unit })
}
