use crate::State;
use stilra_trace::profile;

const SECOND: u64 = 1_000_000_000;
const COOLDOWN: u64 = 300 * SECOND;

pub(super) fn test_stall() -> Option<u64> {
    let ns = std::env::var("WM_TEST_PROFILE_STALL_NS")
        .ok()?
        .parse::<u64>()
        .ok()?;

    (ns > 0 && ns <= 250_000_000).then_some(ns)
}

pub(super) fn test_lanes(headless: bool, marker: u64) {
    const PRODUCERS: usize = 17;

    if !headless || marker != 0 || test_stall().is_none() {
        return;
    }

    // Keep every claimed lane live until every test producer has written.
    let written = std::sync::Barrier::new(PRODUCERS);
    std::thread::scope(|scope| {
        for _ in 0..PRODUCERS {
            scope.spawn(|| {
                stilra_trace::profile::instant!("profile-test-lane");
                written.wait();
            });
        }
    });
}

#[derive(Clone, Copy)]
enum Trigger {
    Manual,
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
            Self::Manual => "manual",
            Self::Severe => "severe",
            Self::Repeated => "repeated",
        }
    }
}

#[derive(Default)]
pub(crate) struct Capture {
    toggle: bool,
    manual: bool,
    /// Save everything recorded since `.0` (monotonic ns); stop recording afterwards when `.1`.
    save: Option<(u64, bool)>,
    automatic: bool,
    pending: Option<Trigger>,
    last_auto: Option<u64>,
    misses: [Option<u64>; 2],
    pub(super) revision: u64,
    cursor_plane: CursorPlane,
    /// `window-grab` span covering the active window drag.
    pub(super) grab: Option<stilra_trace::profile::Span>,
}

impl Capture {
    pub(crate) fn request_toggle(&mut self) {
        self.toggle = !self.toggle;
    }

    pub(super) fn take_toggle(&mut self) -> bool {
        std::mem::take(&mut self.toggle)
    }

    pub(crate) fn configure(&mut self, setting: Option<bool>) {
        self.automatic = setting.unwrap_or(true);
        self.misses = [None; 2];
        self.pending = None;
    }

    /// `profile-session-max` in MiB; default 2 GiB.
    pub(crate) fn set_session_max(&mut self, mib: Option<u32>) {
        profile::set_session_max_bytes(u64::from(mib.unwrap_or(2048)) << 20);
    }

    pub(crate) fn config_saved(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.force_software_cursor(false);
    }

    pub(crate) fn request_manual(&mut self) {
        self.manual = true;
    }

    /// Package everything recorded since `since_ns`; `stop` ends the recording once saved.
    pub(super) fn request_save(&mut self, since_ns: u64, stop: bool) {
        self.save = Some((since_ns, stop));
    }

    pub(crate) fn reset_misses(&mut self) {
        self.misses = [None; 2];
        self.pending = None;
    }

    pub(crate) fn frame(&mut self, now: u64, elapsed: u64, period: u64, missed: bool) {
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

    pub(crate) fn software_cursor(&self) -> bool {
        self.cursor_plane == CursorPlane::Software
    }

    pub(crate) fn set_cursor_plane(&mut self, present: bool) {
        if !present {
            self.cursor_plane = CursorPlane::Unavailable;
        } else if self.cursor_plane == CursorPlane::Unavailable {
            self.cursor_plane = CursorPlane::Automatic;
        }
    }

    pub(super) fn cursor_plane(&self) -> bool {
        self.cursor_plane != CursorPlane::Unavailable
    }

    pub(super) fn force_software_cursor(&mut self, force: bool) {
        if self.cursor_plane() {
            self.cursor_plane = if force {
                CursorPlane::Software
            } else {
                CursorPlane::Automatic
            };
        }
    }

    pub(super) fn flush(state: &mut State) {
        let manual = std::mem::take(&mut state.profile_capture.manual);
        let automatic = state.profile_capture.pending.take();
        let save = state.profile_capture.save.take();

        if let Some((since, stop)) = save
            && profile::enabled()
        {
            let since = since.to_string();
            let mut command = vec!["stilra-profile", "_rolling", "manual", &since];
            command.extend(stop.then_some("stop"));

            if let Err(error) = state.programs.run_session(&command) {
                state.show_banner(&format!("Could not start stilra-profile: {error}"));
            }
        }

        if !manual && automatic.is_none() {
            return;
        }

        if !profile::enabled() {
            if manual {
                state.show_banner("Enable profiling with STILRA_PROFILE=1 or bind profile toggle.");
            }

            return;
        }

        for trigger in manual
            .then_some(Trigger::Manual)
            .into_iter()
            .chain(automatic)
        {
            let cutoff = stilra_sys::time::monotonic_ns().saturating_sub(10 * SECOND);

            if let Err(error) = state.programs.run_session(&[
                "stilra-profile",
                "_rolling",
                trigger.name(),
                &cutoff.to_string(),
            ]) && matches!(trigger, Trigger::Manual)
            {
                let message = if error.kind() == std::io::ErrorKind::NotFound {
                    "Profile dump needs stilra-profile on the session PATH.".to_owned()
                } else {
                    format!("Could not start stilra-profile: {error}")
                };
                state.show_banner(&message);
            }
        }
    }
}
