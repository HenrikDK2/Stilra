//! Fixed stand-in for setup's Nix/dev preparation commands (run as `nix`, `dev`, `cloud-nix-prep`);
//! Cargo runs separately for real. Appends `<name> <args>` to `CLOUD_SETUP_TEST_LOG`.

use std::io::Write;

fn main() -> std::process::ExitCode {
    let mut args = std::env::args();
    let name = args
        .next()
        .and_then(|path| path.rsplit('/').next().map(str::to_string))
        .unwrap_or_default();
    let Some(log) = std::env::var_os("CLOUD_SETUP_TEST_LOG") else {
        eprintln!("CLOUD_SETUP_TEST_LOG is required");
        return std::process::ExitCode::FAILURE;
    };
    let mut line = name;

    for arg in args {
        line.push(' ');
        line.push_str(&arg);
    }

    line.push('\n');
    let written = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .and_then(|mut file| file.write_all(line.as_bytes()));

    if written.is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
