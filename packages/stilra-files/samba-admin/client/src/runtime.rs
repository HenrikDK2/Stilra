//! Root-only runtime state and checks for the running service.
use std::io;
use stilra_json::{Dict, Value};
pub use stilra_samba_admin_api::runtime::*;

/// Root only: the fault the helper last recorded. A missing file is none.
pub fn fault() -> Option<Fault> {
    let bytes = stilra_sys::fs::read_regular_limited(std::path::Path::new(FILE), 4096).ok()?;
    match stilra_json::parse(&bytes).ok()?.get("fault") {
        Value::Str(code) => Fault::parse(code),
        _ => None,
    }
}

/// Root only: record why sharing is off, or `None` once it runs.
pub fn record(fault: Option<Fault>) -> io::Result<()> {
    let mut dict = Dict::new();
    if let Some(fault) = fault {
        dict.insert("fault", Value::Str(fault.code().into()));
    }
    let text = stilra_json::dumps(&Value::Dict(dict), stilra_json::Style::Indent) + "\n";
    stilra_os_api::AtomicWrite::private(FILE).write(text.as_bytes())
}

/// Whether smbd runs now: its pid file names a live `smbd`.
pub fn smbd_running() -> bool {
    let pid = std::fs::read_to_string(SMBD_PID).unwrap_or_default();
    pid.trim().parse::<u32>().is_ok_and(|pid| {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "smbd")
    })
}

pub const SMBD_PID: &str = "/run/samba/smbd.pid";

/// Root only. The guard runs while it publishes its networks.
pub fn measure(guard: bool) -> Runtime {
    Runtime {
        smbd: smbd_running(),
        guard,
        fault: fault(),
    }
}
