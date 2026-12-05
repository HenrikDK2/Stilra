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
mod power;
mod reading;

use command::{Command, USAGE};
use stilra_app::CommandSocket;

fn run(command: Command) -> app::Result<()> {
    if command == Command::Power {
        return power::run();
    }

    let path = stilra_os::xdg::runtime_dir()
        .ok_or_else(|| std::io::Error::other("XDG_RUNTIME_DIR is not set"))?
        .join("osd.sock");
    if let Some(socket) = CommandSocket::claim(path, &command.line())? {
        indicator::run(command, socket)?;
    }

    Ok(())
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
