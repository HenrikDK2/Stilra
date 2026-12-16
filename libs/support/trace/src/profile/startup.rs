//! Startup phase marks for `just bench-stress --startup`: one line per mark appended to the
//! file named by `STILRA_STARTUP_MARKS`. Without the variable a mark costs one cached check.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::OnceLock;
use stilra_sys::scheduling::process_cpu_ns;
use stilra_sys::time::monotonic_ns;
use stilra_sys_profiling::instructions::user_instructions;

fn sink() -> Option<&'static File> {
    static SINK: OnceLock<Option<File>> = OnceLock::new();

    SINK.get_or_init(|| {
        let path = std::env::var_os("STILRA_STARTUP_MARKS")?;

        OpenOptions::new().append(true).create(true).open(path).ok()
    })
    .as_ref()
}

/// `name mono_ns process_cpu_ns instructions` (`-` without a counter).
pub(super) fn record(name: &str) {
    let Some(mut file) = sink() else {
        return;
    };
    let instructions =
        user_instructions().map_or_else(|| "-".to_owned(), |count| count.to_string());
    let line = format!(
        "{name} {} {} {instructions}\n",
        monotonic_ns(),
        process_cpu_ns()
    );

    let _ = file.write_all(line.as_bytes());
}
