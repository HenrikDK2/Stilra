//! `stilra shortcuts`: list the global shortcuts apps registered and edit them.
//!
//! Talks to the portal's `org.stilra.PortalShortcuts` interface on the session bus
//! (`List`, `Manage`: the calls open to every peer), with no privilege of its own.
//! `SetTrigger` and `Revoke` stay the portal frontend's, so there is no `set` or
//! `revoke` here: the editor records a key or a mouse button and has Remove. Some
//! apps only record keys in their own UI.

use std::io;
use stilra_dbus::{Connection, Kind, Message, Proxy, Value, wait_reply};

pub const USAGE: &str = concat!(
    "usage: stilra shortcuts               list apps and their shortcuts\n",
    "       stilra shortcuts manage [APP]  open the editor: record a key or a mouse\n",
    "                                      button (side, extra, ...) or Remove"
);

const PORTAL: &str = "org.freedesktop.impl.portal.desktop.wm";
const MANAGE: Proxy = Proxy::new(
    "/org/freedesktop/portal/desktop",
    "org.stilra.PortalShortcuts",
);
const TIMEOUT_NS: u64 = 10_000_000_000;

struct Entry {
    app: String,
    id: String,
    description: String,
    trigger: String,
}

fn call(member: &str, args: &[&str]) -> Result<Vec<Value>, crate::CliError> {
    let body = args
        .iter()
        .map(|arg| Value::String((*arg).into()))
        .collect();
    let mut bus =
        Connection::session().map_err(|source| crate::CliError::Io(Some("session bus"), source))?;
    let request = MANAGE.call(PORTAL, member, body);
    let reply = wait_reply(&mut bus, request, TIMEOUT_NS, |serial, messages| {
        messages
            .into_iter()
            .find(|message| message.reply_serial == Some(serial))
    })
    .map_err(|source| match source.kind() {
        io::ErrorKind::TimedOut => crate::CliError::Message("the portal did not answer"),
        _ => crate::CliError::Io(Some("portal"), source),
    })?;

    reply_body(reply)
}

fn reply_body(reply: Message) -> Result<Vec<Value>, crate::CliError> {
    if reply.kind != Kind::Error {
        return Ok(reply.body);
    }

    let name = reply.error_name.unwrap_or_default();

    let text = match reply.body.first() {
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    };

    Err(crate::CliError::Portal(name, text))
}

fn entries() -> Result<Vec<Entry>, crate::CliError> {
    let body = call("List", &[])?;
    let Some(Value::Array(_, rows)) = body.into_iter().next() else {
        return Err(crate::CliError::Message("unexpected List reply"));
    };

    let text = |value: Option<&Value>| match value {
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    };

    Ok(rows
        .iter()
        .filter_map(|row| match row {
            Value::Struct(fields) => Some(Entry {
                app: text(fields.first()),
                id: text(fields.get(1)),
                description: text(fields.get(2)),
                trigger: text(fields.get(3)),
            }),
            _ => None,
        })
        .collect())
}

fn print(entries: &[Entry]) {
    if entries.is_empty() {
        println!("no apps have registered shortcuts");
    }

    for entry in entries {
        let trigger = if entry.trigger.is_empty() {
            "(none)"
        } else {
            &entry.trigger
        };

        println!(
            "{}\t{}\t{}\t{}",
            entry.app, entry.id, trigger, entry.description
        );
    }
}

/// The distinct apps; the portal lists entries grouped by app.
fn apps(entries: &[Entry]) -> Vec<&str> {
    let mut apps: Vec<&str> = entries.iter().map(|entry| entry.app.as_str()).collect();
    apps.dedup();

    apps
}

pub(crate) fn run(args: &[String]) -> Result<(), crate::CliError> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();

    match words.as_slice() {
        [] => {
            print(&entries()?);
            Ok(())
        }
        ["manage"] => {
            let all = entries()?;

            match apps(&all).as_slice() {
                [app] => call("Manage", &[app]).map(drop),
                _ => {
                    print(&all);
                    Err(crate::CliError::Message(
                        "pick one: stilra shortcuts manage APP",
                    ))
                }
            }
        }
        ["manage", app] => call("Manage", &[app]).map(drop),
        _ => Err(crate::CliError::Message(USAGE)),
    }
}
