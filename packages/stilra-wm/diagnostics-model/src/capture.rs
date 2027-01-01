//! When a profile capture is saved: on request, or after frames that missed badly.
use stilra_trace::profile;

const SECOND: u64 = 1_000_000_000;
const COOLDOWN: u64 = 300 * SECOND;

#[derive(Clone, Copy)]
enum Trigger {
    Severe,
    Repeated,
}

#[derive(Default, PartialEq, Eq)]
enum CursorPlane {
    #[default]
    Unavailable,
    Automatic,
    Software,
}

impl Trigger {
    fn name(self) -> &'static str {
        match self {
            Self::Severe => "severe",
            Self::Repeated => "repeated",
        }
    }
}

#[derive(Default)]
pub struct Capture {
    toggle: bool,
    /// Save everything recorded since `.0` (monotonic ns); stop recording afterwards when `.1`.
    save: Option<(u64, bool)>,
    automatic: bool,
    pending: Option<Trigger>,
    last_auto: Option<u64>,
    misses: [Option<u64>; 2],
    pub revision: u64,
    cursor_plane: CursorPlane,
    /// `window-grab` span covering the active window drag.
    pub grab: Option<stilra_trace::profile::Span>,
}

impl Capture {
    pub fn request_toggle(&mut self) {
        self.toggle = !self.toggle;
    }

    pub fn take_toggle(&mut self) -> bool {
        std::mem::take(&mut self.toggle)
    }

    pub fn configure(&mut self, setting: Option<bool>) {
        self.automatic = setting.unwrap_or(true);
        self.misses = [None; 2];
        self.pending = None;
    }

    /// `profile-session-max` in MiB; default 2 GiB.
    pub fn set_session_max(&mut self, mib: Option<u32>) {
        profile::set_session_max_bytes(u64::from(mib.unwrap_or(2048)) << 20);
    }

    pub fn config_saved(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.force_software_cursor(false);
    }

    /// Package everything recorded since `since_ns`; `stop` ends the recording once saved.
    pub fn request_save(&mut self, since_ns: u64, stop: bool) {
        self.save = Some((since_ns, stop));
    }

    pub fn reset_misses(&mut self) {
        self.misses = [None; 2];
        self.pending = None;
    }

    pub fn frame(&mut self, now: u64, elapsed: u64, period: u64, missed: bool) {
        if !self.automatic
            || !profile::enabled()
            || period == 0
            || self
                .last_auto
                .is_some_and(|last| now.saturating_sub(last) < COOLDOWN)
        {
            return;
        }

        let trigger = if elapsed > period.saturating_mul(4) {
            Trigger::Severe
        } else if missed {
            let oldest = self.misses[0];
            self.misses = [self.misses[1], Some(now)];

            if oldest.is_none_or(|oldest| now.saturating_sub(oldest) > SECOND) {
                return;
            }

            Trigger::Repeated
        } else {
            return;
        };

        self.last_auto = Some(now);
        self.pending = Some(trigger);
        stilra_trace::profile::instant!("profile-auto-trigger");
    }

    pub fn software_cursor(&self) -> bool {
        self.cursor_plane == CursorPlane::Software
    }

    pub fn set_cursor_plane(&mut self, present: bool) {
        if !present {
            self.cursor_plane = CursorPlane::Unavailable;
        } else if self.cursor_plane == CursorPlane::Unavailable {
            self.cursor_plane = CursorPlane::Automatic;
        }
    }

    pub fn cursor_plane(&self) -> bool {
        self.cursor_plane != CursorPlane::Unavailable
    }

    pub fn force_software_cursor(&mut self, force: bool) {
        if self.cursor_plane() {
            self.cursor_plane = if force {
                CursorPlane::Software
            } else {
                CursorPlane::Automatic
            };
        }
    }

    /// The requested save, once: everything since `.0` (monotonic ns), stopping when `.1`.
    pub fn take_save(&mut self) -> Option<(u64, bool)> {
        self.save.take()
    }

    /// The name of the automatic capture that is due, once.
    pub fn take_automatic(&mut self) -> Option<&'static str> {
        self.pending.take().map(Trigger::name)
    }
}
