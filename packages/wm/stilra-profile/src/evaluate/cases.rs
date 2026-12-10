//! Defect case builders of the diagnosis corpus (port of `scripts/profile/cases.py`).

use super::corpus::{Commits, MS, PID, T0, Trace};
use super::corpus_rows::{Rows, process_row, sample};
use crate::obj;

const T0_US: i64 = 10_000_000;

/// The owner's capture: fast focus switching, Firefox SHM ingest on the main thread.
pub(super) fn firefox_shm_focus_switch() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames_at(120.0, Some(4.5e9), 300_000, &[]);
    trace.keys(6.0, 0.0, 4.5e9, &[46, 49]);
    trace.commits(&Commits {
        end: Some(4.5e9),
        damage: 0.4,
        ..Commits::new(49, 66.0, (1.77 * MS as f64) as i64)
    });
    trace.commits(&Commits {
        end: Some(4.5e9),
        pid: 5600,
        ..Commits::new(46, 20.0, 100_000)
    });
    trace.frame_rows(&Rows {
        rate: 120,
        surface: 49,
        app: "firefox",
        pid: 5490,
        same: false,
    });

    trace
}

pub(super) fn full_upload() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames(60.0);
    trace.commits(&Commits {
        damage: 1.0,
        size: (3200, 2400),
        pid: 6000,
        ..Commits::new(7, 60.0, 300_000)
    });

    for index in 0..360 {
        let at = (f64::from(index) * 1e9 / 60.0) as i64 + 400_000;
        trace.span("surface-full-upload", at, 1_500_000, &[7]);
    }

    trace
}

pub(super) fn commit_storm() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames(60.0);
    trace.commits(&Commits {
        size: (800, 600),
        pid: 6100,
        ..Commits::new(12, 600.0, 50_000)
    });

    trace
}

pub(super) fn idle_wakeups() -> Trace {
    let mut trace = Trace::new(8);

    for index in 0..160 {
        trace.wake((f64::from(index) * 1e9 / 20.0) as i64, 100_000, 14);
    }

    trace
}

pub(super) fn frame_callbacks() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames(120.0);

    for index in 0..2400 {
        let at = (f64::from(index) * 1e9 / 400.0) as i64 + 600_000;
        trace.span("frame-callbacks", at, 50_000, &[]);
    }

    trace
}

pub(super) fn duplicate_copy() -> Trace {
    let mut trace = Trace::new(4);
    trace.frames(30.0);
    trace.commits(&Commits {
        size: (5120, 1440),
        pid: 6200,
        ..Commits::new(3, 2.0, 50_000)
    });
    trace.memory("Surface pixel copy", 3, 28 << 20, 0);
    trace.memory("Surface Vulkan texture", 3, 30 << 20, 0);
    trace.events.push(obj! {
        "name" => "memory:Sample",
        "ph" => "C",
        "ts" => T0_US,
        "pid" => 1000,
        "tid" => 0,
        "args" => obj! { "value" => 0 },
    });

    trace
}

pub(super) fn memory_growth() -> Trace {
    let mut trace = Trace::new(20);
    trace.frames(30.0);
    trace.grow("firefox", 2000, 200, 420);

    trace
}

/// The wm's PSS rises 40 MiB, all of it profiler ring pages: recording cost, not a leak.
pub(super) fn memory_growth_profiler() -> Trace {
    let mut trace = Trace::new(20);
    trace.frames(30.0);
    trace.grow("wm", PID, 100, 140);

    for row in &mut trace.samples {
        let processes = row
            .as_dict_mut()
            .and_then(|dict| dict.get_mut("processes"))
            .and_then(|processes| processes.as_list_mut());

        if let Some(first) = processes.and_then(|processes| processes.first_mut()) {
            first.set("utime", 0);
        }
    }

    trace.memory("Profiler rings resident", 0, 0, 0);
    trace.memory("Profiler rings resident", 0, 40 << 20, 20_000_000_000);

    trace
}

pub(super) fn overdraw() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames(120.0);

    for index in 0..720 {
        let at = (index as f64 * 1e9 / 120.0) as i64;
        trace.mark("frame-paint-area", at, &[index, 14_700_000, 500_000, 1]);
    }

    trace
}

pub(super) fn compose_blur() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames_at(100.0, None, 2_000_000, &[("blur", 0.8)]);

    trace
}

pub(super) fn profiler_overhead() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames(30.0);
    trace.overwritten = 50_000;
    trace.collector_cpu = 3.0;

    trace
}

/// A long async fence wait is not CPU: nothing may be blamed for it.
pub(super) fn fence_wait_only() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames_at(100.0, None, 200_000, &[]);

    for index in 0..600 {
        trace.span("fence", index * 10_000_000 + 400_000, 5 * MS, &[]);
    }

    trace
}

pub(super) fn no_change_frames() -> Trace {
    let mut trace = Trace::new(6);
    trace.frames(60.0);
    trace.commits(&Commits {
        size: (1200, 800),
        damage: 0.02,
        pid: 6300,
        ..Commits::new(5, 1.0, 60_000)
    });
    trace.frame_rows(&Rows {
        rate: 60,
        surface: 5,
        app: "foot",
        pid: 6300,
        same: true,
    });

    trace
}

pub(super) fn clean_typing() -> Trace {
    let mut trace = Trace::new(6);
    trace.keys(8.0, 0.0, 6e9, &[5]);
    trace.frames(8.0);
    trace.commits(&Commits {
        size: (1200, 800),
        damage: 0.02,
        pid: 6300,
        ..Commits::new(5, 8.0, 60_000)
    });

    trace
}

/// Rolling-dump resource history: Firefox busy, wm and panel light.
pub(super) fn process_cpu_split() -> Trace {
    let mut trace = Trace::new(10);
    trace.frames(60.0);

    for tick in 0..41 {
        let row =
            |name: &str, pid: i64, percent: i64| process_row(name, pid, percent * tick / 4, 1);
        let processes = vec![
            row("firefox", 5490, 50),
            row("wm", 5400, 9),
            row("panel", 5500, 1),
        ];
        trace
            .samples
            .push(sample(T0 + tick * 250_000_000, processes));
    }

    trace
}
