use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn wait_for_teardown(line: &[u8]) -> io::Result<()> {
    io::stdout().write_all(line)?;
    io::stdout().flush()?;
    // No fixture deadline or retry: the parent must terminate the namespace owner.
    loop {
        std::thread::park();
    }
}

pub fn run(socket: &Path, logs: &Path) -> io::Result<()> {
    let mode = std::env::var(crate::MODE).map_err(io::Error::other)?;
    let namespace = fs::read_link("/proc/self/ns/pid")?;
    fs::write(
        logs.join("namespace"),
        namespace.as_os_str().as_encoded_bytes(),
    )?;
    fs::write(logs.join("reached"), &mode)?;
    let runtime = socket
        .parent()
        .ok_or_else(|| io::Error::other("socket has no parent"))?;

    match mode.as_str() {
        "readiness-utf8" => return wait_for_teardown(b"\xff\n"),
        "readiness-text" => return wait_for_teardown(b"not-ready\n"),
        "connect" => return wait_for_teardown(b"ready\n"),
        "bus-readiness" => {
            let shim = runtime.join("shims/dbus-daemon");
            fs::write(&shim, "#!/bin/sh\nexit 7\n")?;
            fs::set_permissions(shim, fs::Permissions::from_mode(0o700))?;
        }
        "pulse" => fs::create_dir(runtime.join("pulse"))?,
        "bus-spawn" | "drop" | "teardown" => {}
        _ => return Err(io::Error::other("unknown lifecycle case")),
    }

    stilra_journey_boot::agent::serve(socket, logs)
}
