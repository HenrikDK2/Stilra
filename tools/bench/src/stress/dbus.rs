//! Session D-Bus calls through `gdbus` (no D-Bus client library in this crate): notifications
//! and name ownership for the stress workloads.

use crate::common::Result;
use std::process::Command;
use std::time::{Duration, Instant};

const NAME: &str = "org.freedesktop.Notifications";
const TOAST_MS: u32 = 20000;

pub(crate) fn call(
    address: &str,
    destination: &str,
    path: &str,
    method: &str,
    params: &[&str],
) -> Result<String> {
    let output = Command::new("gdbus")
        .args([
            "call",
            "--timeout",
            "5",
            "--address",
            address,
            "--dest",
            destination,
            "--object-path",
            path,
            "--method",
            method,
        ])
        .args(params)
        .output()
        .map_err(|e| format!("gdbus: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "gdbus {method}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn notify(address: &str, title: &str, body: &str) -> Result<()> {
    let params = [
        "Bench",
        "uint32 0",
        "",
        title,
        body,
        "@as []",
        "@a{sv} {}",
        &format!("int32 {TOAST_MS}"),
    ];
    call(
        address,
        NAME,
        "/org/freedesktop/Notifications",
        &format!("{NAME}.Notify"),
        &params,
    )
    .map(|_| ())
}

pub(crate) fn owns(address: &str, name: &str) -> Result<bool> {
    let reply = call(
        address,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus.NameHasOwner",
        &[name],
    )?;
    match reply.trim() {
        "(true,)" => Ok(true),
        "(false,)" => Ok(false),
        _ => Err(format!("invalid NameHasOwner reply for {name}: {reply}")),
    }
}

pub(crate) fn wait_owner(address: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if owns(address, NAME)? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("nobody owns {NAME}"))
}
