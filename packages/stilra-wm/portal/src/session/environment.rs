//! Session environment push after the portal owns its name (phase1
//! `## Session environment`): D-Bus activation environment, systemd user
//! environment, then one restart of a frontend that started without
//! `XDG_CURRENT_DESKTOP=wm`.
use crate::{
    dbus::bus::{Awaiting, Bus},
    session::systemd,
};

use std::io;
use stilra_dbus::{Kind, Message, Type, Value};

const SERVICE: &str = "org.freedesktop.systemd1.Service";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const FRONTEND_UNIT: &str = "xdg-desktop-portal.service";
const DESKTOP_MARKER: &[u8] = b"XDG_CURRENT_DESKTOP=wm";

/// Reply steps of the frontend restart check.
#[derive(Debug)]
pub enum Step {
    /// GetUnit: the frontend unit's object path.
    Unit,
    /// Properties.Get MainPID of the frontend service.
    MainPid,
    /// UpdateActivationEnvironment, SetEnvironment or TryRestartUnit.
    Done,
}

/// The variables wm sets for its children, as pushed to D-Bus and systemd.
fn variables() -> Vec<(String, String)> {
    let mut variables = vec![
        ("XDG_CURRENT_DESKTOP".to_owned(), "wm".to_owned()),
        ("XDG_SESSION_TYPE".to_owned(), "wayland".to_owned()),
        ("NIXOS_OZONE_WL".to_owned(), "1".to_owned()),
        ("ELECTRON_OZONE_PLATFORM_HINT".to_owned(), "auto".to_owned()),
    ];

    if let Ok(display) = std::env::var("WAYLAND_DISPLAY") {
        variables.push(("WAYLAND_DISPLAY".to_owned(), display));
    }

    variables
}

/// Sends both environment updates and starts the frontend check.
pub fn push(bus: &mut Bus) -> io::Result<()> {
    let variables = variables();

    let pairs = variables.iter().map(|(key, value)| {
        Value::Entry(
            Box::new(Value::String(key.clone())),
            Box::new(Value::String(value.clone())),
        )
    });

    let entry_type = Type::Entry(Box::new(Type::Basic('s')), Box::new(Type::Basic('s')));
    let activation = Value::Array(entry_type, pairs.collect());

    bus.call(
        Message::bus("UpdateActivationEnvironment", vec![activation]),
        Awaiting::Environment(Step::Done),
    )?;

    let assignments = variables
        .iter()
        .map(|(key, value)| Value::String(format!("{key}={value}")))
        .collect();

    let set_environment = systemd::manager_call(
        "SetEnvironment",
        vec![Value::Array(Type::Basic('s'), assignments)],
    );

    bus.call(set_environment, Awaiting::Environment(Step::Done))?;

    let get_unit = systemd::manager_call("GetUnit", vec![Value::String(FRONTEND_UNIT.into())]);

    bus.call(get_unit, Awaiting::Environment(Step::Unit))
}

/// Advances the frontend check. Errors (no systemd, unit not loaded) end it.
pub fn reply(bus: &mut Bus, step: Step, reply: &Message) -> io::Result<()> {
    if reply.kind != Kind::Return {
        return Ok(());
    }

    match (step, reply.body.as_slice()) {
        (Step::Unit, [Value::Path(unit)]) => {
            let main_pid = systemd::call(
                unit,
                PROPERTIES,
                "Get",
                vec![
                    Value::String(SERVICE.into()),
                    Value::String("MainPID".into()),
                ],
            );

            bus.call(main_pid, Awaiting::Environment(Step::MainPid))
        }
        (Step::MainPid, [Value::Variant(pid)]) => match pid.as_ref() {
            Value::U32(pid) if *pid != 0 && !has_desktop(*pid) => restart_frontend(bus),
            _ => Ok(()),
        },
        _ => Ok(()),
    }
}

/// True when the process environment already names this desktop, or when it
/// cannot be read (the process is gone or belongs to someone else).
fn has_desktop(pid: u32) -> bool {
    let Ok(environment) = std::fs::read(format!("/proc/{pid}/environ")) else {
        return true;
    };

    environment
        .split(|&byte| byte == 0)
        .any(|entry| entry == DESKTOP_MARKER)
}

fn restart_frontend(bus: &mut Bus) -> io::Result<()> {
    let restart = systemd::manager_call(
        "TryRestartUnit",
        vec![
            Value::String(FRONTEND_UNIT.into()),
            Value::String("replace".into()),
        ],
    );

    bus.call(restart, Awaiting::Environment(Step::Done))
}
