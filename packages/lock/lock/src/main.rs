//! Lock screen client and the watcher that starts it.
//!
//! `lock` locks the session through ext-session-lock-v1, shows the clock, the
//! user and a password field, and exits 0 after a correct password. Passwords
//! are checked by the system's `unix_chkpwd` helper (see `auth.rs`).
//! `lock --watch [--sleep on|off]` stays resident and starts the lock screen
//! when logind asks (`loginctl lock-session`, suspend).

#![forbid(unsafe_code)]

mod app;
mod auth;
mod background;
mod fingerprint;
mod identity;
mod paint;
mod screen;
mod shake;
mod watch;

const USAGE: &str = "lock [--watch [--sleep on|off] [--idle SECONDS]]";

/// Reads `--watch` options; `None` for a plain lock.
fn watch_options(args: &[String]) -> Result<Option<watch::Options>, String> {
    if args.is_empty() {
        return Ok(None);
    }

    let mut options = watch::Options {
        lock_on_sleep: true,
    };

    let mut words = args.iter();

    if words.next().map(String::as_str) != Some("--watch") {
        return Err(format!("unknown argument '{}'", args[0]));
    }

    while let Some(word) = words.next() {
        let value = words.next().map(String::as_str);

        match (word.as_str(), value) {
            ("--sleep", Some("on")) => options.lock_on_sleep = true,
            ("--sleep", Some("off")) => options.lock_on_sleep = false,
            // Idle locking needs an idle source in the compositor; the value is accepted for it.
            ("--idle", Some(_)) => {}
            _ => return Err(format!("bad argument '{word}'")),
        }
    }

    Ok(Some(options))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let options = watch_options(&args).unwrap_or_else(|error| {
        eprintln!("lock: {error}\n{USAGE}");
        std::process::exit(2)
    });

    let result = match options {
        Some(options) => watch::run(options).map(|()| 0),
        None => app::run(),
    };

    match result {
        Ok(status) => std::process::exit(status),
        Err(error) => {
            eprintln!("lock: {error}");
            std::process::exit(1);
        }
    }
}
