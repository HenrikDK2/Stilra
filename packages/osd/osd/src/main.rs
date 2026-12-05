//! Hardware-key indicators and the fullscreen power menu launched by wm.

#![forbid(unsafe_code)]

mod audio;
mod brightness;
mod command;
mod power;
mod reading;

use command::{Command, USAGE};
use std::time::Duration;
use stilra_app::timed_overlay::TimedOverlay;

fn main() {
    stilra_app::command_cli("osd", USAGE, Command::parse, |command| {
        if command == Command::Power {
            return power::run();
        }

        let mut brightness = brightness::Brightness::default();
        let visible = Duration::from_millis(1500) / stilra_os::time::scale();

        TimedOverlay::new("osd", visible).run_with_audio(
            command,
            |command| command.indicator(&mut brightness),
            audio::apply,
        )
    });
}
