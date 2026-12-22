//! What a login put on screen, told in the log once per transition and output,
//! so that a plain frame shows without reading pixels back. The greeter's
//! compositor tells what the display handoff copied; the desktop tells whether
//! its first frames had a wallpaper.

use super::Screen;
use crate::state::{State, Surface};
use wm_core::layout::Rect;

const MS: u64 = 1_000_000;
/// A monitor first drawn later than this after the desktop starts is no part of
/// its login.
const WINDOW_NS: u64 = 10_000 * MS;
/// A wallpaper still missing after this long is no longer looked for.
const GIVE_UP_NS: u64 = 60_000 * MS;

/// Why the first frame stopped waiting for a wallpaper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    NotWaited,
    Wallpaper,
    TimedOut,
}

/// Why the greeter's compositor stopped keeping its last frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HoldEnd {
    TimedOut,
    SessionEnded,
}

/// One line of the log. It carries numbers, flags and fixed words only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Note {
    HoldStarted,
    HoldEnded {
        reason: HoldEnd,
        held_ms: u64,
    },
    /// The display handoff copied a frame composed this long after the greeter
    /// disconnected; before it if negative.
    Handoff {
        output: u32,
        login_screen: bool,
        after_disconnect_ms: Option<i64>,
    },
    FirstFrame {
        output: u32,
        wallpaper: bool,
        waited_ms: u64,
        wait: Wait,
        black: bool,
    },
    PlainBackground {
        output: u32,
        waited_ms: u64,
    },
    WallpaperReplacedPlain {
        output: u32,
        plain_ms: u64,
    },
    WallpaperMissing {
        output: u32,
        plain_ms: u64,
    },
}

impl Note {
    pub(super) fn hold_ended(reason: HoldEnd, since: u64, now: u64) -> Self {
        Self::HoldEnded {
            reason,
            held_ms: now.saturating_sub(since) / MS,
        }
    }

    /// Whether it tells of a plain frame.
    pub(crate) fn warns(self) -> bool {
        matches!(
            self,
            Self::PlainBackground { .. }
                | Self::Handoff {
                    login_screen: false,
                    ..
                }
        )
    }

    fn log(self) {
        let level = if self.warns() {
            stilra_log::Level::Warn
        } else {
            stilra_log::Level::Info
        };

        match self {
            Self::HoldStarted => stilra_log::event!(level, "kms", "login exit hold started"),
            Self::HoldEnded { reason, held_ms } => stilra_log::event!(
                level,
                "kms",
                reason = reason,
                held_ms = held_ms,
                "login exit hold ended"
            ),
            Self::Handoff {
                output,
                login_screen,
                after_disconnect_ms,
            } => stilra_log::event!(
                level,
                "kms",
                output = output,
                login_screen = login_screen,
                after_disconnect_ms = after_disconnect_ms,
                "login handoff frame"
            ),
            Self::FirstFrame {
                output,
                wallpaper,
                waited_ms,
                wait,
                black,
            } => stilra_log::event!(
                level,
                "kms",
                output = output,
                wallpaper = wallpaper,
                waited_ms = waited_ms,
                wait = wait,
                black = black,
                "login first frame"
            ),
            Self::PlainBackground { output, waited_ms } => stilra_log::event!(
                level,
                "kms",
                output = output,
                waited_ms = waited_ms,
                "login plain background"
            ),
            Self::WallpaperReplacedPlain { output, plain_ms } => stilra_log::event!(
                level,
                "kms",
                output = output,
                plain_ms = plain_ms,
                "login wallpaper replaced plain background"
            ),
            Self::WallpaperMissing { output, plain_ms } => stilra_log::event!(
                level,
                "kms",
                output = output,
                plain_ms = plain_ms,
                "login wallpaper still missing"
            ),
        }
    }
}

/// The last composed frame of a monitor of the greeter's compositor.
struct Composed {
    output: u32,
    at: u64,
    login_screen: bool,
}

/// A monitor of the desktop whose login is being told.
struct Watch {
    output: u32,
    plain_since: Option<u64>,
    done: bool,
}

/// Holds one entry per monitor, made with its first frame.
#[derive(Default)]
pub(super) struct Report {
    /// When the desktop first revealed itself.
    pub(super) started: Option<u64>,
    pub(super) wait: Option<Wait>,
    composed: Vec<Composed>,
    watches: Vec<Watch>,
    #[cfg(feature = "unit-tests")]
    notes: Vec<Note>,
}

fn is_wallpaper(surface: &Surface, canvas: Rect) -> bool {
    surface.mapped
        && surface.order.layer == -2
        && surface.layer_shell.namespace == "wallpaper"
        && surface
            .rect
            .is_some_and(|rect| !rect.clip(canvas).is_empty())
}

impl State {
    #[cfg(feature = "unit-tests")]
    pub(crate) fn login_notes(&self) -> &[Note] {
        &self.render.anim.login.report.notes
    }

    pub(super) fn login_note(&mut self, note: Note) {
        note.log();
        #[cfg(feature = "unit-tests")]
        self.render.anim.login.report.notes.push(note);
    }

    /// The desktop reveals itself: its login starts here.
    pub(crate) fn login_revealed(&mut self, now: u64) {
        let report = &mut self.render.anim.login.report;
        report.started.get_or_insert(now);
    }

    /// A composed frame of `output` was committed.
    pub(crate) fn login_frame_composed(&mut self, output: u32, now: u64) {
        if self.session.greeter {
            self.greeter_composed(output, now);
        } else {
            self.desktop_composed(output, now);
        }
    }

    fn greeter_composed(&mut self, output: u32, now: u64) {
        let login_screen = self.surfaces.iter().any(|surface| {
            surface.mapped
                && surface
                    .lock
                    .as_ref()
                    .and_then(|lock| lock.output(&self.session.lock, &self.outputs))
                    .is_some_and(|shown| shown.id == output)
        });
        let frame = Composed {
            output,
            at: now,
            login_screen,
        };
        let composed = &mut self.render.anim.login.report.composed;

        match composed.iter_mut().find(|last| last.output == output) {
            Some(last) => *last = frame,
            None => composed.push(frame),
        }
    }

    fn desktop_composed(&mut self, output: u32, now: u64) {
        let report = &self.render.anim.login.report;
        let Some(started) = report.started else {
            return;
        };
        let known = report.watches.iter().position(|w| w.output == output);
        let late = now.saturating_sub(started) > WINDOW_NS;

        if known.map_or(late, |at| report.watches[at].done) || self.session.lock.locked() {
            return;
        }

        let Some(canvas) = self.output_by_id(output).map(|output| output.canvas) else {
            return;
        };
        let wallpaper = self.surfaces.iter().any(|s| is_wallpaper(s, canvas));
        let black = self
            .render
            .anim
            .session_shades(canvas)
            .any(|(rect, color)| !rect.is_empty() && color.alpha > 0);
        let waited_ms = now.saturating_sub(started) / MS;
        let at = known.unwrap_or_else(|| {
            let login = &self.render.anim.login;
            let waited = login.content.contains(&output);
            let wait = login.report.wait.filter(|_| waited);
            self.login_note(Note::FirstFrame {
                output,
                wallpaper,
                waited_ms,
                wait: wait.unwrap_or(Wait::NotWaited),
                black,
            });
            let watches = &mut self.render.anim.login.report.watches;
            watches.push(Watch {
                output,
                plain_since: None,
                done: false,
            });
            watches.len() - 1
        });
        let wanted = self.session.programs.wallpaper_wanted();
        let watch = &mut self.render.anim.login.report.watches[at];
        let plain_for = watch
            .plain_since
            .map(|since| now.saturating_sub(since) / MS);
        let note = match plain_for {
            _ if wallpaper => {
                watch.done = true;
                plain_for.map(|plain_ms| Note::WallpaperReplacedPlain { output, plain_ms })
            }
            _ if !wanted => {
                watch.done = true;
                None
            }
            Some(plain_ms) if plain_ms >= GIVE_UP_NS / MS => {
                watch.done = true;
                Some(Note::WallpaperMissing { output, plain_ms })
            }
            None if !black => {
                watch.plain_since = Some(now);
                Some(Note::PlainBackground { output, waited_ms })
            }
            _ => None,
        };

        if let Some(note) = note {
            self.login_note(note);
        }
    }

    /// The greeter's compositor ends with a sign-in.
    pub(crate) fn login_session_ends(&mut self, now: u64) {
        let screen = &mut self.render.anim.login.screen;

        if let Screen::Leaving { since, .. } = *screen {
            *screen = Screen::Absent;
            self.login_note(Note::hold_ended(HoldEnd::SessionEnded, since, now));
        }
    }

    /// The display handoff copied the last frame of `output`; the greeter had
    /// disconnected at `disconnected`, if it had.
    pub(crate) fn login_handoff(&mut self, output: u32, disconnected: Option<u64>) {
        let composed = &self.render.anim.login.report.composed;
        let Some(frame) = composed.iter().find(|frame| frame.output == output) else {
            return;
        };
        let after_disconnect_ms =
            disconnected.map(|gone| (frame.at as i64).saturating_sub(gone as i64) / MS as i64);
        let note = Note::Handoff {
            output,
            login_screen: frame.login_screen,
            after_disconnect_ms,
        };
        self.login_note(note);
    }
}
