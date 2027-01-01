//! Holds the picture across a login. The greeter's compositor keeps the login
//! screen's last frame while the greeter ends. Outputs that still show it after a
//! display handoff skip the black reveal and briefly wait for the wallpaper.
use crate::handlers::session::session_lock::surface::SessionLockSurfaceState as _;
use crate::render::{
    animation::login::report::LoginReportState as _, effects::EffectsSurface as _,
};
pub(crate) mod report;

use crate::state::State;
use report::{HoldEnd, Note, Report, Wait};
use std::collections::HashSet;
use wayland_server::{
    Resource,
    backend::{ClientId, WeakHandle},
    protocol::wl_surface::WlSurface,
};

/// The longest the first present waits for the wallpaper's first buffer.
const HOLD_NS: u64 = 500_000_000;
/// The longest the greeter's compositor waits for the greeter to end once its
/// connection closed.
const EXIT_NS: u64 = 2_000_000_000;

#[derive(Default)]
pub(crate) struct Login {
    /// Output ids whose neutral frame was retained and holds content.
    content: HashSet<u32>,
    until: Option<u64>,
    screen: Screen,
    report: Report,
}

/// The login screen, as the greeter's own compositor sees it.
#[derive(Default)]
enum Screen {
    #[default]
    Absent,
    /// A lock surface was mapped, drawn over this connection.
    Shown(Connection),
    /// The connection closed: the last frame stays from `since` `until` then.
    Leaving { since: u64, until: u64 },
}

struct Connection {
    client: ClientId,
    display: WeakHandle,
}

impl Connection {
    fn of(surface: &WlSurface) -> Option<Self> {
        Some(Self {
            client: surface.client()?.id(),
            display: surface.handle().clone(),
        })
    }

    fn open(&self) -> bool {
        self.display
            .upgrade()
            .is_some_and(|display| display.get_client_data(self.client.clone()).is_ok())
    }
}

/// Animation login behaviour of the compositor.
pub(crate) trait AnimationLoginState {
    /// `outputs` kept the greeter's picture (retained and content, per connector).
    /// Call before the first reveal.
    fn begin_login(&mut self, outputs: &[u32]);
    fn login_content(&self) -> HashSet<u32>;
    /// The greeter closes its connection before its process ends, and the display
    /// handoff copies what is on screen after that: compose nothing meanwhile.
    /// Lock surfaces that go while the greeter stays, as with a monitor, are
    /// drawn at once.
    fn greeter_exit_hold(&mut self, now: u64) -> Option<u64>;
    /// The deadline the next present may wait for: in the greeter's compositor
    /// while the greeter ends, else while an output with content has no mapped
    /// wallpaper yet. The wallpaper wait ends for good once it passes or is met.
    fn login_hold(&mut self, now: u64) -> Option<u64>;
}

impl AnimationLoginState for State {
    fn begin_login(&mut self, outputs: &[u32]) {
        let now = stilra_sys::time::monotonic_ns();
        let login = &mut self.render.anim.login;
        login.content = outputs.iter().copied().collect();
        login.until = (!outputs.is_empty()).then_some(now + HOLD_NS);
    }

    #[inline]
    fn login_content(&self) -> HashSet<u32> {
        self.render.anim.login.content.clone()
    }

    fn greeter_exit_hold(&mut self, now: u64) -> Option<u64> {
        if !self.session.greeter || !self.session.lock.locked() {
            return None;
        }

        let shown = self
            .lock_surface_id()
            .and_then(|id| self.surfaces.iter().find(|surface| surface.id == id))
            .and_then(|surface| Connection::of(&surface.obj));
        let screen = &mut self.render.anim.login.screen;
        let mut note = None;
        *screen = match (shown, std::mem::take(screen)) {
            (Some(connection), _) => Screen::Shown(connection),
            (None, Screen::Shown(connection)) if connection.open() => Screen::Shown(connection),
            (None, Screen::Shown(_)) => {
                note = Some(Note::HoldStarted);
                Screen::Leaving {
                    since: now,
                    until: now + EXIT_NS,
                }
            }
            (None, Screen::Leaving { since, until }) if now < until => {
                Screen::Leaving { since, until }
            }
            (None, Screen::Leaving { since, .. }) => {
                note = Some(Note::hold_ended(HoldEnd::TimedOut, since, now));
                Screen::Absent
            }
            (None, Screen::Absent) => Screen::Absent,
        };

        let until = match *screen {
            Screen::Leaving { until, .. } => Some(until),
            _ => None,
        };

        if let Some(note) = note {
            self.login_note(note);
        }

        until
    }

    fn login_hold(&mut self, now: u64) -> Option<u64> {
        if let Some(until) = self.greeter_exit_hold(now) {
            return Some(until);
        }

        let until = self.render.anim.login.until?;
        let waiting = self.outputs.iter().any(|output| {
            self.render.anim.login.content.contains(&output.id)
                && !self.surfaces.iter().any(|surface| {
                    surface.wallpaper_source()
                        && surface
                            .rect
                            .is_some_and(|rect| !rect.clip(output.canvas).is_empty())
                })
        });
        if now < until && waiting {
            return Some(until);
        }
        self.render.anim.login.until = None;
        self.render.anim.login.report.wait = Some(if waiting {
            Wait::TimedOut
        } else {
            Wait::Wallpaper
        });
        None
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
