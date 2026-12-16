//! Flow helper: a stand-in for xdg-desktop-portal that drives a real `wm-portal`.
//!
//! It owns `org.freedesktop.portal.Desktop` on the session bus and reads one
//! command per stdin line; every answer is one stdout line:
//!
//! - `pickcolor` -> `color R G B` (0-255) or `response N`
//! - `session HANDLE` -> `session N`
//! - `bind HANDLE id|description|trigger ...` -> `bound id=description ...`
//!   or `response N`
//! - signals of GlobalShortcuts -> `signal NAME id=...`
//! - `ready` once the name is owned.
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::File,
    io::{self, Read, Write},
    os::fd::AsFd,
};

use stilra_dbus::{Connection, Kind, Message, Type, Value};
use stilra_sys::event::Poll;

const PORTAL: &str = "org.freedesktop.impl.portal.desktop.wm";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.impl.portal.GlobalShortcuts";
const MANAGE: &str = "org.stilra.PortalShortcuts";
const SCREENSHOT: &str = "org.freedesktop.impl.portal.Screenshot";
const SCREENCAST: &str = "org.freedesktop.impl.portal.ScreenCast";
const APP: &str = "org.example.Flow";
const REQUEST: &str = "/org/freedesktop/portal/desktop/request/1_1/flow";

const BUS: u64 = 1;
const STDIN: u64 = 2;

#[derive(Clone, Copy)]
enum Answer {
    Name,
    Color,
    Session,
    Bind,
    Manage,
    Share,
    Screenshot,
}

fn options(items: Vec<(&str, Value)>) -> Value {
    Value::dict_sv(
        items
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value)),
    )
}

fn string(text: &str) -> Value {
    Value::String(text.into())
}

/// `a(sa{sv})` from `id|description|trigger` words.
fn shortcuts(words: &[&str]) -> Value {
    let entries = words.iter().map(|word| {
        let mut fields = word.split('|');
        let id = fields.next().unwrap_or("");
        let description = fields.next().unwrap_or("");
        let trigger = fields.next().unwrap_or("");
        let mut properties = vec![("description", string(description))];

        if !trigger.is_empty() {
            properties.push(("preferred_trigger", string(trigger)));
        }

        Value::Struct(vec![string(id), options(properties)])
    });

    let dictionary = Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )));

    Value::Array(
        Type::Struct(vec![Type::Basic('s'), dictionary]),
        entries.collect(),
    )
}

fn call(interface: &str, member: &str, body: Vec<Value>) -> Message {
    Message::call(PORTAL, OBJECT, interface, member, body)
}

/// One line for a reply.
fn describe(answer: Answer, reply: &Message) -> String {
    if matches!(answer, Answer::Manage) && reply.kind == Kind::Return {
        return "managed".into();
    }

    let [Value::U32(code), results] = reply.body.as_slice() else {
        return format!("error {:?}", reply.error_name);
    };

    let results: BTreeMap<String, Value> = results
        .as_dict_sv()
        .map(|entries| {
            entries
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.clone()))
                .collect()
        })
        .unwrap_or_default();

    match answer {
        Answer::Color => match results.get("color") {
            Some(Value::Struct(channels)) => {
                let bytes: Vec<String> = channels
                    .iter()
                    .map(|channel| match channel {
                        Value::Double(value) => format!("{}", (value * 255.0).round() as u8),
                        _ => "?".into(),
                    })
                    .collect();

                format!("color {}", bytes.join(" "))
            }
            _ => format!("response {code}"),
        },
        Answer::Bind if *code == 0 => {
            let Some(Value::Array(_, entries)) = results.get("shortcuts") else {
                return "bound".into();
            };

            format!("bound{}", listed(entries))
        }
        Answer::Session => format!("session {code}"),
        Answer::Share if *code == 0 => {
            let Some(Value::Array(_, streams)) = results.get("streams") else {
                return "missing streams".into();
            };

            let Some(Value::Struct(fields)) = streams.first() else {
                return "missing stream".into();
            };

            let properties = fields[1].as_dict_sv().unwrap();

            match properties.get("source_type") {
                Some(Value::U32(source_type)) => format!("shared {source_type}"),
                _ => "missing source_type".into(),
            }
        }
        _ => format!("response {code}"),
    }
}

/// ` id=trigger_description` for each shortcut entry.
fn listed(entries: &[Value]) -> String {
    let mut line = String::new();

    for entry in entries {
        let Value::Struct(fields) = entry else {
            continue;
        };

        let [Value::String(id), properties] = fields.as_slice() else {
            continue;
        };

        let trigger = properties
            .as_dict_sv()
            .ok()
            .and_then(|map| match map.get("trigger_description") {
                Some(Value::String(text)) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default();

        let _ = write!(line, " {id}={}", trigger.replace(' ', "_"));
    }

    line
}

fn main() -> io::Result<()> {
    let mut bus = Connection::session()?;
    let mut pending: BTreeMap<u32, Answer> = BTreeMap::new();
    let mut input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let mut text = String::new();
    let poll = Poll::new()?;

    poll.watch(bus.as_fd(), BUS)?;
    poll.watch(input.as_fd(), STDIN)?;
    bus.add_match(&format!("type='signal',interface='{SHORTCUTS}'"))?;

    let serial = bus.request_name("org.freedesktop.portal.Desktop", 4)?;

    pending.insert(serial, Answer::Name);

    let mut out = io::stdout();

    loop {
        match poll.wait()? {
            BUS => {
                for message in bus.poll_read()? {
                    match message.kind {
                        Kind::Return | Kind::Error => {
                            let Some(answer) =
                                message.reply_serial.and_then(|s| pending.remove(&s))
                            else {
                                continue;
                            };

                            if let Answer::Name = answer {
                                writeln!(out, "ready")?;
                            } else {
                                writeln!(out, "{}", describe(answer, &message))?;
                            }
                        }
                        Kind::Signal if message.interface.as_deref() == Some(SHORTCUTS) => {
                            let member = message.member.as_deref().unwrap_or("");

                            let shown = match message.body.as_slice() {
                                [_, Value::Array(_, entries)] => listed(entries),
                                [_, Value::String(id), ..] => format!(" id={id}"),
                                _ => String::new(),
                            };

                            writeln!(out, "signal {member}{shown}")?;
                        }
                        _ => {}
                    }

                    out.flush()?;
                }
            }
            STDIN => {
                let mut buffer = [0u8; 4096];
                let count = input.read(&mut buffer)?;

                if count == 0 {
                    return Ok(());
                }

                text.push_str(&String::from_utf8_lossy(&buffer[..count]));

                while let Some(end) = text.find('\n') {
                    let line: String = text.drain(..=end).collect();
                    let words: Vec<&str> = line.split_whitespace().collect();

                    let Some((answer, message)) = command(&words) else {
                        continue;
                    };

                    let serial = bus.send(message)?;

                    pending.insert(serial, answer);
                }
            }
            _ => {}
        }

        if bus.wants_write() {
            bus.flush()?;
        }
    }
}

/// The call a stdin command stands for.
fn command(words: &[&str]) -> Option<(Answer, Message)> {
    let pair = match words {
        ["create" | "select" | "share", handle, app] => {
            let mut args = vec![
                Value::Path(REQUEST.into()),
                Value::Path((*handle).into()),
                string(app),
            ];

            let (answer, member, choices) = match words[0] {
                "create" => (Answer::Session, "CreateSession", vec![]),
                "select" => (
                    Answer::Session,
                    "SelectSources",
                    vec![("types", Value::U32(3))],
                ),
                _ => {
                    args.push(string(""));
                    (Answer::Share, "Start", vec![])
                }
            };

            args.push(options(choices));
            (answer, call(SCREENCAST, member, args))
        }
        ["manage"] => (Answer::Manage, call(MANAGE, "Manage", vec![string(APP)])),
        ["screenshot"] => (
            Answer::Screenshot,
            call(
                SCREENSHOT,
                "Screenshot",
                vec![
                    Value::Path(REQUEST.into()),
                    string(APP),
                    string(""),
                    options(vec![
                        ("interactive", Value::Bool(true)),
                        ("clipboard", Value::Bool(true)),
                    ]),
                ],
            ),
        ),
        ["pickcolor"] => (
            Answer::Color,
            call(
                SCREENSHOT,
                "PickColor",
                vec![
                    Value::Path(REQUEST.into()),
                    string(APP),
                    string(""),
                    options(vec![]),
                ],
            ),
        ),
        ["session", handle] => (
            Answer::Session,
            call(
                SHORTCUTS,
                "CreateSession",
                vec![
                    Value::Path(REQUEST.into()),
                    Value::Path((*handle).into()),
                    string(APP),
                    options(vec![]),
                ],
            ),
        ),
        ["bind", handle, rest @ ..] => (
            Answer::Bind,
            call(
                SHORTCUTS,
                "BindShortcuts",
                vec![
                    Value::Path(REQUEST.into()),
                    Value::Path((*handle).into()),
                    shortcuts(rest),
                    string(""),
                    options(vec![]),
                ],
            ),
        ),
        _ => return None,
    };

    Some(pair)
}
