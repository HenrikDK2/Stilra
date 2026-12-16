//! Host-only lifecycle checks: run outside tools/scripts/dev/sandbox, inside the Nix shell.
//! This executable is also the controlled agent inside each real Bubblewrap namespace.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use stilra_journey_boot::host::Host;

#[path = "sandbox_lifecycle/cases.rs"]
mod cases;
#[path = "sandbox_lifecycle/agent.rs"]
mod fixture_agent;

const MODE: &str = "STILRA_SANDBOX_LIFECYCLE_CASE";
const CASES: &[&str] = &[
    "readiness-utf8",
    "readiness-text",
    "connect",
    "bus-spawn",
    "bus-readiness",
    "pulse",
    "drop",
    "teardown",
];

fn check(output: &Path) -> io::Result<()> {
    let repo = std::env::current_dir()?;
    let mut host = Host::from_env(&repo)?;
    if !host
        .path
        .split(':')
        .any(|entry| Path::new(entry).join("dbus-daemon").is_file())
    {
        return Err(io::Error::other("dbus-daemon missing from the Nix PATH"));
    }

    fs::create_dir_all(output)?;
    let evidence = fs::canonicalize(output)?.join(format!("run-{}", std::process::id()));
    fs::create_dir(&evidence)?;
    host.binaries = evidence.join("bin");
    fs::create_dir(&host.binaries)?;
    let executable = host.binaries.join("journey-boot");
    fs::copy(std::env::current_exe()?, &executable)?;
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;

    for mode in CASES {
        cases::check(&host, mode, &evidence)?;
    }

    fs::write(
        evidence.join("summary.json"),
        format!("{{\"cases\":{},\"passed\":{}}}\n", CASES.len(), CASES.len()),
    )?;
    println!(
        "sandbox lifecycle: {} passed; {}",
        CASES.len(),
        evidence.display()
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["agent", socket, logs] => fixture_agent::run(Path::new(socket), Path::new(logs)),
        ["check", output] => check(&PathBuf::from(output)),
        _ => Err(io::Error::other(
            "usage: sandbox_lifecycle check EVIDENCE_DIRECTORY",
        )),
    }
}
