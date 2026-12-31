//! D-Bus calls and replies of the shortcut journeys.
use super::*;

pub(super) fn s(text: &str) -> Value {
    Value::String(text.into())
}

pub(super) fn request(token: &str) -> Value {
    Value::Path(format!(
        "/org/freedesktop/portal/desktop/request/1_1/{token}"
    ))
}

pub(super) fn sv_type() -> Type {
    Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )))
}

/// `a(sa{sv})` with one shortcut.
pub(super) fn shortcut(id: &str, description: &str, preferred: &str) -> Value {
    let mut properties = vec![("description", s(description))];

    if !preferred.is_empty() {
        properties.push(("preferred_trigger", s(preferred)));
    }

    Value::Array(
        Type::Struct(vec![Type::Basic('s'), sv_type()]),
        vec![Value::Struct(vec![s(id), options(properties)])],
    )
}

pub(super) fn boot(journey: &mut Journey) -> Desk {
    let mut desk = Desk::start(journey);
    desk.wm_portal(journey, env!("CARGO_BIN_EXE_stilra-portal"), &[]);
    desk.add_match(journey, &format!("type='signal',interface='{SHORTCUTS}'"));
    let create = Desk::impl_call(
        SHORTCUTS,
        "CreateSession",
        vec![
            request("create"),
            Value::Path(SESSION.into()),
            s(APP),
            options(vec![]),
        ],
    );
    let serial = desk.send(create);
    let reply = desk.reply(journey, serial);
    assert_eq!(response(&reply).0, 0, "CreateSession: {reply:?}");

    desk
}

/// Sends BindShortcuts and waits for its dialog; returns the call serial.
pub(super) fn bind(journey: &mut Journey, desk: &mut Desk, token: &str, shortcuts: Value) -> u32 {
    let call = Desk::impl_call(
        SHORTCUTS,
        "BindShortcuts",
        vec![
            request(token),
            Value::Path(SESSION.into()),
            shortcuts,
            s(""),
            options(vec![]),
        ],
    );
    let serial = desk.send(call);
    desk.until(journey, "the shortcut dialog", |journey, _| {
        journey.layer("wm-share").is_some()
    });

    serial
}

/// `(id, trigger_description)` of each shortcut in a bind answer.
pub(super) fn bound(reply: &Message) -> Vec<(String, String)> {
    let (code, results) = response(reply);
    assert_eq!(code, 0, "bind answer {reply:?}");
    let Some(Value::Array(_, entries)) = results.get("shortcuts") else {
        panic!("no shortcuts in {results:?}");
    };

    entries.iter().map(entry).collect()
}

pub(super) fn entry(value: &Value) -> (String, String) {
    let Value::Struct(fields) = value else {
        panic!("shortcut {value:?}")
    };

    let [Value::String(id), properties] = fields.as_slice() else {
        panic!("{fields:?}")
    };

    let trigger = match properties
        .as_dict_sv()
        .ok()
        .and_then(|m| m.get("trigger_description").cloned())
    {
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    };

    (id.clone(), trigger)
}

pub(super) fn signal(journey: &mut Journey, desk: &mut Desk, member: &'static str) -> Message {
    desk.until_message(journey, &format!("the {member} signal"), |m| {
        m.kind == Kind::Signal && m.member.as_deref() == Some(member)
    })
}
