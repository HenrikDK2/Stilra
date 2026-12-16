//! Hardware-key indicators and the fullscreen power menu launched by wm.

#![forbid(unsafe_code)]

mod audio;
mod brightness;
mod command;
mod power;
mod reading;
mod sound;

use command::{Command, USAGE};
use stilra_app::timed_overlay::TimedOverlay;

fn main() {
    let _logs = stilra_log::init("osd");

    stilra_app::command_cli("osd", USAGE, Command::parse, |command| {
        stilra_app::profiling::on_exit("osd", || {
            if command == Command::Power {
                return power::run();
            }

            if command == Command::MicMute {
                return TimedOverlay::standard("osd-microphone")
                    .centered_glyph()
                    .run_with_audio(
                        command,
                        |command| match command {
                            Command::MicMute => {
                                // Called once with the confirmed state of this key toggle.
                                stilra_app::timed_overlay::Request::SourceMute(|muted| {
                                    sound::play(muted);
                                    reading::Reading::Microphone { muted }
                                })
                            }
                            _ => stilra_app::timed_overlay::Request::Ignore,
                        },
                        audio::apply,
                    );
            }

            let mut brightness = brightness::Brightness::default();
            TimedOverlay::standard("osd").run_with_audio(
                command,
                |command| command.indicator(&mut brightness),
                audio::apply,
            )
        })
    });
}
