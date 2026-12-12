//! Short sound cues for microphone mute and unmute, played by an installed player.
//!
//! Order: the freedesktop sound theme (`sounds/<theme>/stereo/<name>.{oga,ogg,wav}` in
//! `$XDG_DATA_HOME` then `$XDG_DATA_DIRS`), then two generated tones written to a temporary
//! WAV (descending for mute, ascending for unmute). The player is `pw-play`, else `paplay`.
//! Nothing is installed or linked for this: with no player the cue is silent.
mod tone;

use std::{
    ffi::OsString,
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// Sound themes searched, in order.
const THEMES: &[&str] = &["freedesktop"];
/// Players tried in order; both take the sound file as their only argument.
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
        let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
        let home = var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|home| Path::new(&home).join(".local/share")));
        let dirs = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        let data_dirs = home
            .into_iter()
            .chain(std::env::split_paths(&dirs))
            .collect();

        Self {
            path: var("PATH").unwrap_or_default(),
            data_dirs,
            scratch: var("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from),
        }
    }

    fn player(&self) -> Option<PathBuf> {
        PLAYERS.iter().find_map(|name| {
            std::env::split_paths(&self.path)
                .map(|dir| dir.join(name))
                .find(|path| {
                    path.metadata()
                        .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
                })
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

    Some(match environment.themed(cue) {
        Some(file) => Plan {
            player,
            file,
            generated: false,
        },
        None => {
            static NEXT_CUE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let seq = NEXT_CUE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

            Plan {
                player,
                file: environment.scratch.join(format!(
                    "stilra-cue-{}-{seq}-{cue:?}.wav",
                    std::process::id()
                )),
                generated: true,
            }
        }
    })
}

/// Plays a cue without blocking: argv only, no shell, output discarded, child reaped by a
/// short-lived thread. Returns whether a player was started.
pub fn play(cue: Cue, environment: &Environment) -> io::Result<bool> {
    let Some(plan) = plan(cue, environment) else {
        return Ok(false);
    };

    if plan.generated {
        let _ = fs::remove_file(&plan.file);
        tone::write(&plan.file, cue)?;
    }

    let child = Command::new(&plan.player)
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
