//! The records of window animations: open, close, retile, workspace slides and border fades.

pub mod ghost;
pub mod indicator;
pub mod login;
pub mod overview;
pub mod peek;
pub mod preview;
pub mod report;
pub mod session;
pub mod swipe;

use ghost::Ghost;
use wm_settings::config::{Animations as Settings, Curve, Motion};
use wm_view_model::animation_path::Path;

/// One frame at 120 Hz.
pub const FIRST_STEP_NS: u64 = 1_000_000_000 / 120;

/// Start, length and easing of one animation.
#[derive(Clone, Copy)]
pub struct Clock {
    pub start: u64,
    pub duration: u64,
    pub curve: Curve,
}

impl Clock {
    /// Eased progress at `now` and whether the animation has finished.
    pub fn progress(self, now: u64) -> (f32, bool) {
        let elapsed = now.saturating_sub(self.start);

        if elapsed >= self.duration {
            return (1.0, true);
        }

        let linear = elapsed as f32 / self.duration as f32;

        (self.curve.apply(linear), false)
    }
}

/// A geometry animation of one live window.
pub struct Track {
    pub id: u32,
    pub kind: &'static str,
    pub clock: Clock,
    pub path: Path,
    /// A fullscreen change keeps its last frame stretched over the new tile past
    /// the clock, until the client answers the size or this time (ns) passes.
    pub hold_until: Option<u64>,
}

/// How long a fullscreen change waits for the client after its animation ends.
pub const HOLD_NS: u64 = 400_000_000;

/// A border color fade of one window after a focus change.
pub struct Fade {
    pub id: u32,
    pub clock: Clock,
    pub from: [u8; 4],
    pub to: [u8; 4],
    /// Fades the handle bar instead of the border.
    pub handle: bool,
}

/// Running animations and their settings.
#[derive(Default)]
pub struct Animations {
    pub settings: Settings,
    /// Test time divisor (`WM_TEST_TIME_SCALE`, headless only).
    pub scale: u32,
    pub test_off: bool,
    pub tracks: Vec<Track>,
    pub ghosts: Vec<Ghost>,
    /// Independent of the surface id because a surface can remap during close.
    pub next_snapshot: u32,
    pub fades: Vec<Fade>,
    pub indicator: indicator::Indicator,
    pub preview: preview::Preview,
    pub session: Vec<session::Reveal>,
    pub panel_fades: Vec<session::PanelFade>,
    pub login: login::Login,
    pub peek: peek::Peek,
    /// Workspace shown at the last arrangement.
    pub workspace: usize,
    pub swipe: swipe::Preview,
    pub overview: overview::Overview,
}

impl Animations {
    /// Texture prefix 10 separates snapshots from HDR and UI textures.
    /// Never reuse a key while a retired texture could await a GPU pass.
    pub fn reserve_snapshot(&mut self) -> Option<u32> {
        let snapshot = self.next_snapshot;
        if snapshot >= 1 << 30 {
            return None;
        }

        self.next_snapshot += 1;
        Some(snapshot)
    }

    /// Applies settings at startup and on reload; running animations finish.
    pub fn configure(&mut self, settings: Settings) {
        self.settings = settings;
        self.settings.enabled &= !self.test_off;
    }

    pub fn overview_duration(&self, ms: u64) -> u64 {
        if self.settings.enabled {
            let duration = self.settings.scaled(std::time::Duration::from_millis(ms));

            duration.as_nanos() as u64 / u64::from(self.scale)
        } else {
            0
        }
    }

    /// `ns` divided by the configured animation `speed`; the SDR white ease follows it too.
    pub fn speed_scaled_ns(&self, ns: u64) -> u64 {
        self.settings
            .scaled(std::time::Duration::from_nanos(ns))
            .as_nanos() as u64
    }

    /// Divides every duration by the test time scale. `WM_TEST_ANIMATIONS=off`
    /// turns animations off whatever the config says (flows default to it).
    pub fn set_time_scale(&mut self, scale: u32) {
        self.scale = scale.max(1);
        self.test_off = stilra_sys::test_var!("WM_TEST_ANIMATIONS").is_some_and(|v| v == "off");
        self.settings.enabled &= !self.test_off;
    }

    /// Running window animations as `(window id, kind)` for headless diagnostics.
    pub fn running_tracks(&self) -> impl Iterator<Item = (u32, &'static str)> + '_ {
        self.tracks.iter().map(|track| (track.id, track.kind))
    }

    /// These effects cover the scene. Hardware planes and native HDR paths
    /// above the composed image would bypass them.
    pub fn scene_overlay(&self) -> bool {
        self.overview.visible() || !self.session.is_empty()
    }

    /// Any animation runs and needs the frame clock.
    pub fn active(&self) -> bool {
        !self.session.is_empty()
            || !self.panel_fades.is_empty()
            || !self.tracks.is_empty()
            || !self.ghosts.is_empty()
            || !self.fades.is_empty()
            || self.preview.active()
            || self.peek.active()
            || self.overview.animating()
    }

    pub fn shell_motion_speed(&self) -> f32 {
        if self.settings.enabled {
            self.settings.speed * self.scale.max(1) as f32
        } else {
            0.0
        }
    }

    /// Whether any window with no tile is currently kept visible by an animation or swipe.
    #[inline]
    pub fn has_shown(&self) -> bool {
        !self.tracks.is_empty() || self.swipe.active()
    }

    /// A window with no tile still draws: sliding out or in, or shown by a workspace swipe.
    pub fn shows(&self, id: u32) -> bool {
        self.tracks.iter().any(|track| track.id == id) || self.swipe.shows(id)
    }

    /// Windows are drawn away from their committed geometry; shortcuts that
    /// present or keep a client image 1:1 must stay off.
    pub fn moving(&self) -> bool {
        !self.panel_fades.is_empty()
            || !self.tracks.is_empty()
            || !self.ghosts.is_empty()
            || self.preview.shown.is_some()
            || self.peek.shown()
            || self.swipe.active()
            || self.scene_overlay()
    }

    /// Clock for a motion starting at `now`; `None` when the motion is off.
    pub fn clock(&self, motion: Motion, now: u64) -> Option<Clock> {
        let duration = self.settings.duration(motion).as_nanos() as u64 / u64::from(self.scale);

        // The first frame already shows one 120 Hz step of motion, so no frame
        // repeats the start state (an invisible window, a tile still off screen).
        let lead = FIRST_STEP_NS / u64::from(self.scale);

        (duration > 0).then_some(Clock {
            start: now.saturating_sub(lead),
            duration,
            curve: motion.curve,
        })
    }

    /// Replaces any geometry track of the same window.
    pub fn start(&mut self, track: Track) {
        self.tracks.retain(|t| t.id != track.id);
        self.tracks.push(track);
    }
}
