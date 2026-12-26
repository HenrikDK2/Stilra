//! Short sound cues for microphone mute and unmute, played by an installed player.
//!
//! Order: the freedesktop sound theme (`sounds/<theme>/stereo/<name>.{oga,ogg,wav}` in
//! `$XDG_DATA_HOME` then `$XDG_DATA_DIRS`), then two generated tones written to a temporary
//! WAV (descending for mute, ascending for unmute). The player is `pw-play`, else `paplay`.
//! Nothing is installed or linked for this: with no player the cue is silent.
mod tone;

use crate::OWN_SOUND_KEY;
use std::{
    ffi::OsString,
    fs, io,
    path::PathBuf,
    process::{Command, Stdio},
};
use stilra_os_api::xdg;

/// Sound themes searched, in order.
const THEMES: &[&str] = &["freedesktop"];
/// Players tried in order; both take the sound file as an argument.
const PLAYERS: &[&str] = &["pw-play", "paplay"];
const EXTENSIONS: &[&str] = &["oga", "ogg", "wav"];

/// Which cue to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Muted,
    Unmuted,
}

impl Cue {
    /// The cue for a confirmed microphone state.
    pub fn microphone(muted: bool) -> Self {
        if muted { Self::Muted } else { Self::Unmuted }
    }

    /// Sound theme names, most specific first. `device-removed` and `device-added` are
    /// freedesktop sound naming specification names and give two distinct sounds.
    pub fn names(self) -> &'static [&'static str] {
        match self {
            Self::Muted => &["microphone-sensitivity-muted", "device-removed"],
            Self::Unmuted => &["microphone-sensitivity-high", "device-added"],
        }
    }
}

/// Where sounds and players are looked up; replaceable for tests.
#[derive(Clone, Debug, Default)]
pub struct Environment {
    pub path: OsString,
    pub data_dirs: Vec<PathBuf>,
    pub scratch: PathBuf,
}

impl Environment {
    /// The process environment.
    pub fn current() -> Self {
        Self {
            path: std::env::var_os("PATH").unwrap_or_default(),
            data_dirs: xdg::data_home()
                .into_iter()
                .chain(xdg::data_dirs())
                .collect(),
            scratch: xdg::runtime_dir().unwrap_or_default(),
        }
    }

    fn player(&self) -> Option<PathBuf> {
        PLAYERS.iter().find_map(|name| {
            stilra_sys::fs::find_executable(name, std::env::split_paths(&self.path))
        })
    }

    fn themed(&self, cue: Cue) -> Option<PathBuf> {
        let mut candidates = cue.names().iter().flat_map(|name| {
            self.data_dirs.iter().flat_map(move |dir| {
                THEMES.iter().flat_map(move |theme| {
                    EXTENSIONS.iter().map(move |extension| {
                        dir.join("sounds")
                            .join(theme)
                            .join("stereo")
                            .join(format!("{name}.{extension}"))
                    })
                })
            })
        });

        candidates.find(|path| path.is_file())
    }
}

/// What a cue will run.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub player: PathBuf,
    pub file: PathBuf,
    /// The file is a generated tone, removed after playing.
    pub generated: bool,
}

/// Chooses the sound without writing anything; `None` when no player exists.
pub fn plan(cue: Cue, environment: &Environment) -> Option<Plan> {
    let player = environment.player()?;

    match environment.themed(cue) {
        Some(file) => Some(Plan {
            player,
            file,
            generated: false,
        }),
        None => {
            if environment.scratch.as_os_str().is_empty() {
                return None;
            }

            let nonce = stilra_os_api::random::hex(12).ok()?;
            Some(Plan {
                player,
                file: environment.scratch.join(format!("stilra-cue-{nonce}.wav")),
                generated: true,
            })
        }
    }
}

/// Marks what `command` plays as a sound of the desktop itself, so volume lists leave it out.
/// The property decides nothing else: name, role and volume stay those of the player.
pub fn mark_own_sound(command: &mut Command) {
    command
        // `paplay` and `pw-play` read one each.
        .env("PULSE_PROP", format!("{OWN_SOUND_KEY}=1"))
        .env("PIPEWIRE_PROPS", format!("{{ {OWN_SOUND_KEY} = 1 }}"));
}

/// Plays a cue without blocking: argv only, no shell, output discarded, child reaped by a
/// short-lived thread. Returns whether a player was started.
pub fn play(cue: Cue, environment: &Environment) -> io::Result<bool> {
    let Some(plan) = plan(cue, environment) else {
        return Ok(false);
    };

    if plan.generated {
        tone::write(&plan.file, cue)?;
    }

    let mut command = Command::new(&plan.player);
    mark_own_sound(&mut command);
    stilra_sys::event::restore_signals_in_child(&mut command);
    let child = command
        .arg(&plan.file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(error) => {
            remove(&plan);
            return Err(error);
        }
    };

    std::thread::spawn(move || {
        let _ = child.wait();
        remove(&plan);
    });

    Ok(true)
}

fn remove(plan: &Plan) {
    if plan.generated {
        let _ = fs::remove_file(&plan.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_cue_returns_none_when_scratch_is_empty() {
        let env = Environment {
            path: OsString::from("/usr/bin:/bin"),
            data_dirs: Vec::new(),
            scratch: PathBuf::new(),
        };
        assert!(plan(Cue::Muted, &env).is_none());
    }
}
