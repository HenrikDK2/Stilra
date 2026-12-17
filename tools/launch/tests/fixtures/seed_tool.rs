//! Stand-in for `stilra-launch` in the seed-target wrapper test: appends the working directory,
//! `CARGO_TARGET_DIR` (or `unset`) and the arguments, each NUL-terminated, to `SEED_TOOL_LOG`.

use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::process::ExitCode;

fn main() -> ExitCode {
    let log = std::env::var_os("SEED_TOOL_LOG").expect("SEED_TOOL_LOG");
    let mut bytes = Vec::new();
    let mut put = |value: &[u8]| {
        bytes.extend_from_slice(value);
        bytes.push(0);
    };
    put(std::env::current_dir().expect("cwd").as_os_str().as_bytes());
    match std::env::var_os("CARGO_TARGET_DIR") {
        Some(dir) => put(dir.as_bytes()),
        None => put(b"unset"),
    }

    for arg in std::env::args_os().skip(1) {
        put(arg.as_bytes());
    }

    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut file| file.write_all(&bytes))
        .expect("write tool log");
    let status = std::env::var("SEED_TEST_STATUS")
        .ok()
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(0);
    ExitCode::from(status)
}
