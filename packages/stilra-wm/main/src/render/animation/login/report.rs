//! What a login put on screen, told in the log once per transition and output,
//! so that a plain frame shows without reading pixels back. The greeter's
//! compositor tells what the display handoff copied; the desktop tells whether
//! its first frames had a wallpaper.

use super::Screen;
use crate::state::{State, Surface};
use wm_core::layout::Rect;
pub(crate) use wm_view_model::login_note::{HoldEnd, Note, Wait};

const MS: u64 = 1_000_000;
/// A monitor first drawn later than this after the desktop starts is no part of
/// its login.
const WINDOW_NS: u64 = 10_000 * MS;
/// A wallpaper still missing after this long is no longer looked for.
const GIVE_UP_NS: u64 = 60_000 * MS;

/// The last composed frame of a monitor of the greeter's compositor.
struct Composed {
    output: u32,
    at: u64,
    login_screen: bool,
}

/// A monitor of the desktop whose login is being told.
struct Watch {
    output: u32,
    /// When its first frame was committed.
    first_at: u64,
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
    /// Wallpaper surfaces and when each first mapped.
    mapped: Vec<(u32, u64)>,
    #[cfg(feature = "unit-tests")]
    notes: Vec<Note>,
}

fn offset_ms(at: u64, from: u64) -> i64 {
    (at as i64).saturating_sub(from as i64) / MS as i64
}

fn is_wallpaper(surface: &Surface, canvas: Rect) -> bool {
    surface.mapped
        && surface.order.layer == -2
        && surface.layer_shell.namespace == "wallpaper"
        && surface
            .rect
            .is_some_and(|rect| !rect.clip(canvas).is_empty())
}

/// Login report behaviour of the compositor.
pub(crate) trait LoginReportState {
    #[cfg(feature = "unit-tests")]
    fn login_notes(&self) -> &[Note];
    fn login_note(&mut self, note: Note);
    /// The desktop reveals itself: its login starts here.
    fn login_revealed(&mut self, now: u64);
    /// A layer surface of the desktop got its first buffer.
    fn login_layer_mapped(&mut self, id: u32, now: u64);
    /// A composed frame of `output` was committed.
    fn login_frame_composed(&mut self, output: u32, now: u64);
    fn greeter_composed(&mut self, output: u32, now: u64);
    fn desktop_composed(&mut self, output: u32, now: u64);
    /// The greeter's compositor ends with a sign-in.
    fn login_session_ends(&mut self, now: u64);
    /// The display handoff copied the last frame of `output`; the greeter had
    /// disconnected at `disconnected`, if it had.
    fn login_handoff(&mut self, output: u32, disconnected: Option<u64>);
}

impl LoginReportState for State {
    #[cfg(feature = "unit-tests")]
    #[inline]
    fn login_notes(&self) -> &[Note] {
        &self.render.anim.login.report.notes
    }

    fn login_note(&mut self, note: Note) {
        note.log();
        #[cfg(feature = "unit-tests")]
        self.render.anim.login.report.notes.push(note);
    }

    fn login_revealed(&mut self, now: u64) {
        let report = &mut self.render.anim.login.report;
        report.started.get_or_insert(now);
    }

    fn login_layer_mapped(&mut self, id: u32, now: u64) {
        let report = &self.render.anim.login.report;
        let over = report
            .started
            .is_some_and(|at| now.saturating_sub(at) > GIVE_UP_NS);

        if self.session.greeter || over || report.mapped.iter().any(|m| m.0 == id) {
            return;
        }

        let wallpaper = self.surfaces.iter().any(|surface| {
            surface.id == id
                && surface.order.layer == -2
                && surface.layer_shell.namespace == "wallpaper"
        });

        if wallpaper {
            self.render.anim.login.report.mapped.push((id, now));
        }
    }

    fn login_frame_composed(&mut self, output: u32, now: u64) {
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
                    .and_then(|lock| {
                        lock.output(self.session.lock.owns(&lock.owner), &self.outputs)
                    })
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
        let shown = self.surfaces.iter().find(|s| is_wallpaper(s, canvas));
        let wallpaper = shown.is_some();
        let mapped = shown
            .and_then(|shown| report.mapped.iter().find(|m| m.0 == shown.id))
            .map(|m| m.1);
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
                kept_picture: waited,
                map_after_commit_ms: mapped.map(|at| offset_ms(at, now)),
            });
            let watches = &mut self.render.anim.login.report.watches;
            watches.push(Watch {
                output,
                first_at: now,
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
                let map_after_commit_ms = mapped.map(|at| offset_ms(at, watch.first_at));
                match plain_for {
                    Some(plain_ms) => Some(Note::WallpaperReplacedPlain {
                        output,
                        plain_ms,
                        map_after_commit_ms,
                    }),
                    // Not the first frame, and none since was plain: the fade was black.
                    None => known.map(|_| Note::WallpaperAfterBlack {
                        output,
                        map_after_commit_ms,
                    }),
                }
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

    fn login_session_ends(&mut self, now: u64) {
        let screen = &mut self.render.anim.login.screen;

        if let Screen::Leaving { since, .. } = *screen {
            *screen = Screen::Absent;
            self.login_note(Note::hold_ended(HoldEnd::SessionEnded, since, now));
        }
    }

    fn login_handoff(&mut self, output: u32, disconnected: Option<u64>) {
        let composed = &self.render.anim.login.report.composed;
        let Some(frame) = composed.iter().find(|frame| frame.output == output) else {
            return;
        };
        let after_disconnect_ms = disconnected.map(|gone| offset_ms(frame.at, gone));
        let note = Note::Handoff {
            output,
            login_screen: frame.login_screen,
            after_disconnect_ms,
        };
        self.login_note(note);
    }
}
