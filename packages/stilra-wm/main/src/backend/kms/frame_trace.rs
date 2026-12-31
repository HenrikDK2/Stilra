use super::{FlipMode, plan::vrr};
use crate::State;
use std::{
    cell::{Cell, RefCell},
    fs::File,
    io,
    os::unix::fs::FileExt,
};

use stilra_sys::{scheduling, time::monotonic_ns};
use stilra_trace::profile;

pub(super) const EBUSY: i32 = 16;

pub(super) fn present_mode(
    sequence: u64,
    state: &State,
    plan: &vrr::Plan,
    modeset: bool,
    flip_mode: &FlipMode,
    enabled: bool,
) {
    profile::observe(false, || {
        let vrr = plan.requested(super::pacing::vrr_wants(state));

        let fallback = if modeset && state.direct.async_flip && !enabled {
            1
        } else if *flip_mode == FlipMode::AsyncRejected && state.direct.async_flip && !enabled {
            2
        } else if vrr && !enabled {
            3
        } else {
            0
        };
        Some((
            "kms-present-mode",
            [
                sequence,
                u64::from(state.direct.async_flip) | (u64::from(vrr) << 1),
                u64::from(!modeset && *flip_mode == FlipMode::Async && !enabled)
                    | (u64::from(enabled) << 1),
                fallback,
            ],
        ))
    });
}

thread_local! {
    static SCHEDSTAT: RefCell<Option<File>> = const { RefCell::new(None) };
    static LATENCY_GRANT: Cell<u64> = const { Cell::new(0) };
    static LIVE_FRAME: Cell<Option<LiveFrame>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct LiveFrame {
    sequence: u64,
    vblank: u64,
    compose: u64,
}

pub(crate) fn latency_grant(priority: stilra_dbus::LatencyPriority) {
    use stilra_dbus::LatencyPriority;
    LATENCY_GRANT.set(match priority {
        LatencyPriority::RealtimeKitRoundRobin => 1,
        LatencyPriority::RealtimeKitHigh => 2,
        LatencyPriority::Nice => 3,
        LatencyPriority::Unchanged => 4,
    });
}

/// `frame-repaint-wake` args: `[sequence, deadline, vblank, run_delay]`; `run_delay` is the
/// loop thread's cumulative run-queue wait (schedstat, ns) at wake. Its difference from the
/// `run_delay` of `frame-repaint-armed` is the scheduler delay this wake suffered.
pub(super) fn wake(sequence: u64, deadline: u64, vblank: impl FnOnce() -> u64) {
    profile::observe(false, || {
        let vblank = vblank();
        LIVE_FRAME.set(Some(LiveFrame {
            sequence,
            vblank,
            compose: 0,
        }));
        Some((
            "frame-repaint-wake",
            [sequence, deadline, vblank, run_delay()],
        ))
    });
}

/// `frame-repaint-armed` args: `[sequence, deadline, run_delay, lead]`; `lead` is the pacing
/// lead in ns the deadline was planned with.
pub(super) fn scheduled(sequence: u64, deadline: u64, lead: u64) {
    profile::instant!(
        "frame-repaint-armed",
        [sequence, deadline, run_delay(), lead]
    );
}

pub(super) fn begin(
    state: &State,
    variable: bool,
    vblank: impl FnOnce() -> u64,
) -> Option<Compose> {
    profile::enabled().then(|| {
        let sequence = state.clock.seq.wrapping_add(1);

        if state.clock.fake_kms {
            profile::instant!("fake-kms-frame", [sequence, 0, 0, 0]);
        }

        let vblank = vblank();
        let start = monotonic_ns();
        let planned = LIVE_FRAME
            .get()
            .filter(|frame| frame.sequence == sequence && frame.compose == 0)
            .map_or(vblank, |frame| frame.vblank);
        LIVE_FRAME.set(Some(LiveFrame {
            sequence,
            vblank: if variable { 0 } else { planned },
            compose: start,
        }));
        profile::instant!(
            "frame-repaint",
            [
                sequence,
                vblank,
                u64::from(variable),
                u64::from(!state.dirty.is_empty())
            ]
        );
        Compose {
            sequence,
            start,
            run_delay: run_delay(),
        }
    })
}

pub(super) fn complete(sequence: u64, presented: u64, refresh: u64) -> Option<(u64, bool)> {
    if !profile::enabled() {
        return None;
    }

    let frame = LIVE_FRAME
        .take()
        .filter(|frame| frame.sequence == sequence)?;
    let missed = frame.vblank != 0 && presented > frame.vblank.saturating_add(refresh / 2);

    Some((presented.saturating_sub(frame.compose), missed))
}

pub(super) struct Compose {
    sequence: u64,
    start: u64,
    run_delay: u64,
}

impl Drop for Compose {
    fn drop(&mut self) {
        let end = monotonic_ns();
        profile::interval(
            "frame-compose",
            self.start,
            end.saturating_sub(self.start),
            [
                self.sequence,
                run_delay().saturating_sub(self.run_delay),
                scheduling::current_cpu().map_or(u64::MAX, u64::from),
                scheduling::current_policy().map_or(u64::MAX, u64::from),
            ],
        );
    }
}

pub(super) fn planes(sequence: u64, software_cursor: bool, on_plane: bool) {
    profile::instant!(
        "frame-planes",
        [
            sequence,
            LATENCY_GRANT.get(),
            u64::from(software_cursor),
            u64::from(on_plane),
        ]
    );
}

pub(super) fn direct(state: &State, primary_fb: Option<u32>) {
    profile::observe(false, || {
        primary_fb?;
        let plan = state.direct.planes.as_ref()?.current()?;
        let crate::render::planes::Primary::Scanout(id) = plan.primary else {
            return None;
        };

        Some((
            "frame-direct",
            [state.clock.seq.wrapping_add(1), u64::from(id), 0, 0],
        ))
    });
}

pub(super) fn atomic(
    sequence: u64,
    test_only: bool,
    commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if !profile::enabled() {
        return commit();
    }

    let start = monotonic_ns();
    let result = commit();

    let status = match &result {
        Ok(()) => 0,
        Err(error) if error.raw_os_error() == Some(EBUSY) => 1,
        Err(_) => 2,
    };

    profile::interval(
        "frame-atomic",
        start,
        monotonic_ns().saturating_sub(start),
        [sequence, status, u64::from(test_only), 0],
    );
    result
}

pub(super) fn test_planes(
    device: &mut (impl super::scanout::Device + ?Sized),
    request: &[super::scanout::request::Assignment],
    current: u64,
) -> io::Result<()> {
    atomic(current.wrapping_add(1), true, || device.test(request))
}

fn run_delay() -> u64 {
    let mut buffer = [0; 128];
    SCHEDSTAT
        .with_borrow_mut(|file| {
            if file.is_none() {
                *file = File::open("/proc/thread-self/schedstat").ok();
            }

            file.as_ref()?.read_at(&mut buffer, 0).ok()
        })
        .and_then(|size| std::str::from_utf8(&buffer[..size]).ok())
        .and_then(|line| line.split_ascii_whitespace().nth(1))
        .and_then(|delay| delay.parse().ok())
        .unwrap_or(0)
}
