//! Stand-in `cargo` for the sandbox registry tests: logs each call and fakes `cargo fetch`.
//!
//! The `SANDBOX_*` variables pick the expected `CARGO_HOME`, exit statuses, a diagnostic, and a
//! SIGTERM during the offline fetch.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::Duration;

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

fn append(log: Option<String>, line: &str) {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log.expect("log variable set"))
        .unwrap();
    writeln!(file, "{line}").unwrap();
}

/// std cannot raise a signal; the sandbox's `/bin/sh` delivers SIGTERM to this process.
fn terminate() -> ! {
    let _ = Command::new("/bin/sh")
        .args(["-c", "kill -TERM \"$PPID\""])
        .status();
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn status(name: &str) -> u8 {
    var(name).map_or(0, |value| value.parse().unwrap_or(1))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    append(var("SANDBOX_CARGO_COMMAND_LOG"), &args.join(" "));
    match args.first().map(String::as_str) {
        Some("--version") => {
            println!("cargo sandbox fixture");
            return ExitCode::SUCCESS;
        }
        Some("fetch") => {}
        _ => return ExitCode::from(2),
    }
    let home = std::env::var("CARGO_HOME").ok();
    let expected = var("SANDBOX_PREPARE_CARGO_HOME").or_else(|| var("SANDBOX_EXPECTED_CARGO_HOME"));
    if home.as_deref().unwrap_or("") != expected.as_deref().unwrap_or("") {
        eprintln!(
            "unexpected Cargo home: {}",
            home.as_deref().unwrap_or("unset")
        );
        return ExitCode::FAILURE;
    }
    let home = home.unwrap_or_default();
    append(var("SANDBOX_CARGO_LOG"), &home);
    let code = if args.iter().any(|arg| arg == "--offline") {
        if var("SANDBOX_OFFLINE_SIGNAL").as_deref() == Some("TERM") {
            terminate();
        }
        let code = status("SANDBOX_OFFLINE_STATUS");
        if code != 0 {
            eprintln!("offline fixture failed");
        }
        code
    } else {
        if var("SANDBOX_ONLINE_DIAGNOSTIC").as_deref() == Some("1") {
            eprintln!("online fixture reached");
        }
        status("SANDBOX_ONLINE_STATUS")
    };
    if code != 0 {
        return ExitCode::from(code);
    }
    for component in ["src", "cache", "index"] {
        fs::create_dir_all(Path::new(&home).join("registry").join(component)).unwrap();
    }
    ExitCode::SUCCESS
}
