//! Transient user scope requests for desktop launches.

use std::io;

use stilra_dbus::{Connection, Kind, Message, Type, Value, wait_reply};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const MANAGER: &str = "org.freedesktop.systemd1.Manager";
const TIMEOUT_NS: u64 = 1_000_000_000;

fn manager(member: &str, body: Vec<Value>) -> Message {
    const NO_AUTO_START: u8 = 2;
    let mut message = Message::call(SYSTEMD, "/org/freedesktop/systemd1", MANAGER, member, body);
    message.flags |= NO_AUTO_START;

    message
}

/// Build a scope request for a PID and an escaped desktop ID.
///
/// ```no_run
/// let (_, request) = stilra_desktop::scope::request(123, "org.example.Editor")?.unwrap();
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn request(pid: u32, escaped_id: &str) -> io::Result<Option<(String, Message)>> {
    if escaped_id.is_empty() {
        return Ok(None);
    }

    let random = stilra_os::random::hex(8)?;
    // The launcher prefix keeps portal app-ID parsing unambiguous.
    let unit = format!("app-wm-{escaped_id}-{random}.scope");

    if unit.len() > 255 {
        return Ok(None);
    }

    let property = |name: &str, value| {
        Value::Struct(vec![
            Value::String(name.into()),
            Value::Variant(Box::new(value)),
        ])
    };

    let property_type = Type::Struct(vec![Type::Basic('s'), Type::Basic('v')]);
    let mut properties = vec![
        property(
            "PIDs",
            Value::Array(Type::Basic('u'), vec![Value::U32(pid)]),
        ),
        property("Slice", Value::String("app.slice".into())),
        property("CollectMode", Value::String("inactive-or-failed".into())),
    ];

    if stilra_log::in_session() {
        for dependency in ["PartOf", "Requisite", "After"] {
            properties.push(property(
                dependency,
                Value::Array(
                    Type::Basic('s'),
                    vec![Value::String("stilra-session.target".into())],
                ),
            ));
        }
    }

    let auxiliary = Type::Struct(vec![
        Type::Basic('s'),
        Type::Array(Box::new(property_type.clone())),
    ]);
    let request = manager(
        "StartTransientUnit",
        vec![
            Value::String(unit.clone()),
            Value::String("fail".into()),
            Value::Array(property_type, properties),
            Value::Array(auxiliary, vec![]),
        ],
    );

    Ok(Some((unit, request)))
}

/// Escape an app ID for a systemd unit name.
pub fn escape(id: &str) -> String {
    use std::fmt::Write as _;

    let mut escaped = String::with_capacity(id.len());

    for (index, byte) in id.bytes().enumerate() {
        let literal = byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_');

        if literal || byte == b'.' && index > 0 {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "\\x{byte:02x}");
        }
    }

    escaped
}

pub(super) fn attach(pid: u32, id: &str) -> io::Result<()> {
    let Some((unit, start)) = request(pid, &escape(id))? else {
        return Ok(());
    };

    let mut bus = Connection::session()?;
    let signal = "JobRemoved";
    let rule = format!("type='signal',sender='{SYSTEMD}',interface='{MANAGER}',member='{signal}'");
    subscribe(
        &mut bus,
        Message::bus("AddMatch", vec![Value::String(rule)]),
    )?;
    subscribe(&mut bus, manager("Subscribe", vec![]))?;

    let result = wait_reply(&mut bus, start, TIMEOUT_NS, |serial, messages| {
        messages.into_iter().find(|message| {
            let failed = message.reply_serial == Some(serial) && message.kind == Kind::Error;
            let scope_completed = message.interface.as_deref() == Some(MANAGER)
                && message.member.as_deref() == Some(signal)
                && matches!(&message.body[..], [_, _, Value::String(name), _] if name == &unit);
            failed || scope_completed
        })
    })?;

    if matches!(&result.body[..], [_, _, _, Value::String(status)] if status == "done") {
        Ok(())
    } else {
        Err(io::Error::other("Systemd could not start app scope"))
    }
}

fn subscribe(bus: &mut Connection, call: Message) -> io::Result<()> {
    let reply = wait_reply(bus, call, TIMEOUT_NS, |serial, messages| {
        messages
            .into_iter()
            .find(|message| message.reply_serial == Some(serial))
    })?;

    if reply.kind == Kind::Return {
        Ok(())
    } else {
        Err(io::Error::other("Systemd scope subscription unavailable"))
    }
}
