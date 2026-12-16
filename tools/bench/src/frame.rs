//! Signals to the compositor of a benchmark session.

use crate::common::Result;
use crate::signal;

/// Sends `USR1` or `KILL` (by name, as `kill -NAME` would) to `pid`.
pub fn signal(pid: u32, name: &str) -> Result<()> {
    let number = match name {
        "USR1" => signal::USR1,
        "KILL" => signal::KILL,
        other => return Err(format!("signal {other}: not supported")),
    };

    signal::send(
        i32::try_from(pid).map_err(|_| format!("pid {pid}"))?,
        number,
    )
    .map_err(|error| format!("kill -{name} {pid}: {error}"))
}
