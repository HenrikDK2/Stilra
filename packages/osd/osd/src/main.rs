//! `osd`: on-screen indicators for volume, brightness, microphone, Caps Lock and keyboard
//! layout, and the power menu (`osd power`).
//!
//! wm starts it from hardware key bindings. Without it those keys do nothing.

#![forbid(unsafe_code)]

mod app;
mod audio;
mod brightness;
mod command;
mod indicator;
mod instance;
mod logind;
mod power;
mod reading;

use command::{Command, USAGE};
use instance::Claim;

fn run(command: Command) -> app::Result<()> {
    if command == Command::Power {
        return power::run();
    }

    match instance::claim(&command)? {
        Claim::Forwarded => Ok(()),
        Claim::Serve(server) => indicator::run(command, server),
    }
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let command = Command::parse(&words).unwrap_or_else(|error| {
        eprintln!("osd: {error}\n{USAGE}");
        std::process::exit(2)
    });

    if let Err(error) = run(command) {
        eprintln!("osd: {error}");
        std::process::exit(1);
    }
}
