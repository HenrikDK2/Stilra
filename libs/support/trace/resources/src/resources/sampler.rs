//! The sampler thread: one wake per tick, no per-tick heap growth after warm-up.
use super::{
    ACTIVITY_GEN, CLIENTS, COMPONENTS, COMPOSITOR_IDLE, CPU_NS, HEAVY_CPU_NS, HEAVY_TICKS,
    IDLE_CPU_NS, IDLE_ELAPSED_NS, LIGHT_CPU_NS, RING, ROWS, RUNNING, Row, SAMPLER_PARKED, Source,
    TICKS, drm,
    procfs::{self, Stat, thread_cpu_ns},
};

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release, SeqCst};
use std::time::Duration;
use stilra_sys_runtime::time::monotonic_ns;

const TOP_CLIENTS: usize = 4;
const SECOND: u64 = 1_000_000_000;
/// Fraction of one core our processes may use per tick before the sampler runs at full rate.
const BUSY_FRACTION: f64 = 0.05;
/// Quiet ticks before backing off to 1 Hz light ticks.
const IDLE_TICKS: u32 = 8;
/// Idle heavy cadence in 1 s ticks: smaps_rollup walks every VMA and DRM fdinfo walks every
/// buffer object, both scale with the Vulkan driver's mappings, so run them rarely.
const IDLE_HEAVY_EVERY: u64 = 30;
const ROLLUP_EVERY: u64 = 5;

mod measure;
use self::measure::measure;

struct Track {
    pid: u32,
    source: Source,
    stat: Stat,
    ema: u64,
    seen: u64,
    tids: Vec<u32>,
    drm_fds: drm::Inventory,
    drm_heavy: u64,
    last: Option<Row>,
}

#[derive(Default)]
struct Pids {
    components: Vec<u32>,
    clients: Vec<u32>,
    rows: Vec<Row>,
}

pub(super) fn run(hz: u64) {
    let mut tracks: Vec<Track> = Vec::with_capacity(64);
    let mut pids = Pids::default();
    let fast = SECOND / hz;
    let mut period = fast;
    let mut next = monotonic_ns();
    let mut tick = 0;
    // Heavy ticks (thread table, smaps_rollup, DRM fdinfo) cost far more than light ones.
    // Busy: heavy once a second at `hz`. Quiet for `IDLE_TICKS`: one light read a second and
    // a heavy tick every 30 s, so an idle process is not kept awake by its own profiler.
    let (mut heavy_every, mut since_heavy, mut heavy_n, mut quiet) = (hz, hz, 0u64, 0u32);
    // Busy until the first full window says otherwise.
    let (mut window, mut used) = ((0u64, 0u64), f64::MAX);
    // One schedstat read per tick: the previous tick's end is this tick's start (we sleep between).
    let mut before = thread_cpu_ns();
    let mut last_activity_gen = ACTIVITY_GEN.load(Acquire);

    while RUNNING.load(Acquire) {
        let now = monotonic_ns();
        let gen_before = ACTIVITY_GEN.load(Acquire);
        let idle_for_tick = COMPOSITOR_IDLE.load(Acquire) && gen_before == last_activity_gen;
        last_activity_gen = gen_before;
        // The wait before this tick was at the idle cadence: count the tick toward the idle cost.
        let idle_tick = period == SECOND && fast != SECOND;
        let heavy = since_heavy >= heavy_every;
        since_heavy = if heavy { 1 } else { since_heavy + 1 };
        heavy_n += u64::from(heavy);
        let (rows, spent) = step(&mut tracks, &mut pids, now, (tick, hz), (heavy, heavy_n));
        let after = thread_cpu_ns();
        let cost = after.saturating_sub(before);
        RING.lock().unwrap().stamp_newest(rows, cost);
        // `spent` is in 1/100 s ticks of our own processes; busy above 5% of one core. One CPU
        // tick in a 100 ms period reads as 10%, so judge over windows of at least a second.
        window = (window.0 + spent, window.1 + period);

        if window.1 >= SECOND {
            used = window.0 as f64 / 100.0 / (window.1 as f64 / SECOND as f64);
            window = (0, 0);
        }

        quiet = if used > BUSY_FRACTION { 0 } else { quiet + 1 };
        let idle = quiet >= IDLE_TICKS;
        period = if idle { SECOND } else { fast };
        heavy_every = if idle { IDLE_HEAVY_EVERY } else { hz };

        if heavy {
            HEAVY_TICKS.fetch_add(1, Relaxed);
            HEAVY_CPU_NS.fetch_add(cost, Relaxed);
        } else {
            LIGHT_CPU_NS.fetch_add(cost, Relaxed);
        }

        if idle_tick {
            IDLE_CPU_NS.fetch_add(cost, Relaxed);
            IDLE_ELAPSED_NS.fetch_add(SECOND, Relaxed);
        }

        TICKS.fetch_add(1, Relaxed);
        CPU_NS.store(after, Relaxed);
        before = after;
        tick += 1;

        // PERF: when the compositor stayed idle across the previous wait with no
        // intervening activity, we just recorded the idle-entry sample; park
        // infinitely (0 wakeups/s) until `set_idle(false)` or `stop()` wakes us.
        if idle_for_tick && COMPOSITOR_IDLE.load(SeqCst) && RUNNING.load(Acquire) {
            SAMPLER_PARKED.store(true, SeqCst);
            if COMPOSITOR_IDLE.load(SeqCst)
                && ACTIVITY_GEN.load(SeqCst) == gen_before
                && RUNNING.load(SeqCst)
            {
                std::thread::park();
            }
            SAMPLER_PARKED.store(false, Release);
            before = thread_cpu_ns();
            next = monotonic_ns();
            last_activity_gen = ACTIVITY_GEN.load(Acquire);
            continue;
        }

        next = (next + period).max(now);
        let left = next.saturating_sub(monotonic_ns());
        std::thread::park_timeout(Duration::from_nanos(left));
    }
}

fn refresh_pids(pids: &mut Pids) {
    pids.clients.clear();
    pids.clients.extend_from_slice(&CLIENTS.lock().unwrap());
    pids.components.clear();

    let socket = COMPONENTS.lock().unwrap().clone();
    let Some((parent, name)) = socket
        .as_deref()
        .and_then(|socket| Some((socket.parent()?, socket.file_name()?.to_owned())))
    else {
        return;
    };

    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };

    for entry in entries.flatten() {
        let file = entry.file_name();
        let bytes = file.as_bytes();

        if let Some(rest) = bytes
            .strip_prefix(name.as_bytes())
            .and_then(|rest| rest.strip_prefix(b"."))
            && let Some(pid) = std::str::from_utf8(rest)
                .ok()
                .and_then(|text| text.parse().ok())
        {
            pids.components.push(pid);
        }
    }
}

fn track_for(tracks: &mut Vec<Track>, pid: u32, source: Source) -> (usize, &mut Track) {
    if let Some(index) = tracks.iter().position(|track| track.pid == pid) {
        tracks[index].source = source;
        return (index, &mut tracks[index]);
    }

    let index = tracks.len();
    tracks.push(Track {
        pid,
        source,
        stat: Stat::default(),
        ema: 0,
        seen: 0,
        tids: Vec::new(),
        drm_fds: drm::Inventory::default(),
        drm_heavy: 0,
        last: None,
    });

    (index, &mut tracks[index])
}

fn consider(ranked: &mut [(u64, usize); TOP_CLIENTS], score: u64, index: usize) {
    // Equal scores retain discovery order, including idle clients.
    if let Some(slot) = ranked
        .iter()
        .position(|&(old, id)| id == usize::MAX || score > old)
    {
        ranked[slot..].rotate_right(1);
        ranked[slot] = (score, index);
    }
}

/// One sampling pass. `rate` is `(tick, hz)`, `cadence` is `(heavy, heavy_index)`.
/// Returns the rows pushed and the CPU ticks our own and component processes spent.
fn step(
    tracks: &mut Vec<Track>,
    pids: &mut Pids,
    now: u64,
    rate: (u64, u64),
    cadence: (bool, u64),
) -> (usize, u64) {
    let (tick, hz) = rate;
    let (heavy, heavy_n) = cadence;
    let mut busy_ticks = 0;

    if heavy {
        refresh_pids(pids);
    }

    let own = std::process::id();
    let mut targets = std::iter::once((own, Source::Stilra))
        .chain(
            pids.components
                .iter()
                .filter(|pid| **pid != own)
                .map(|pid| (*pid, Source::Component)),
        )
        .chain(
            pids.clients
                .iter()
                // perf-ok: small bounded `components`; linear scan beats building an index
                .filter(|pid| **pid != own && !pids.components.contains(pid))
                .map(|pid| (*pid, Source::Client)),
        );
    let mut buffer = [0; 1024];
    let mut path = [0; 96];
    let mut clients = [(0u64, usize::MAX); TOP_CLIENTS];

    for (pid, source) in targets.by_ref() {
        let bytes = procfs::read(
            procfs::path(&mut path, format_args!("/proc/{pid}/stat")),
            &mut buffer,
        );
        // PERF: reuse index from track_for instead of rescanning tracks for each client.
        let (index, track) = track_for(tracks, pid, source);

        let Some(stat) = procfs::stat(bytes) else {
            continue;
        };

        let spent = (stat.utime + stat.stime).saturating_sub(track.stat.utime + track.stat.stime);
        let fresh = track.seen == 0 || track.stat.started != stat.started;

        if fresh {
            track.last = None;
            track.drm_fds = drm::Inventory::default();
            track.drm_heavy = 0;
        }

        if !fresh && !matches!(source, Source::Client) {
            busy_ticks += spent;
        }

        track.ema = if fresh {
            0
        } else {
            track.ema / 4 * 3 + spent * 100
        };
        track.stat = stat;
        track.seen = tick + 1;

        if matches!(source, Source::Client) {
            consider(&mut clients, track.ema, index);
        }
    }

    let chosen = clients.map(|(_, index)| index);

    // PERF: collect rows into reusable scratch buffer and lock RING once per step.
    pids.rows.clear();

    for (index, track) in tracks.iter_mut().enumerate() {
        let wanted = track.seen == tick + 1
            && (!matches!(track.source, Source::Client) || chosen.contains(&index));

        if wanted {
            pids.rows.push(measure(track, now, heavy_n, heavy));
        }
    }

    let rows = pids.rows.len();
    if rows > 0 {
        let mut ring = RING.lock().unwrap();
        for row in pids.rows.drain(..) {
            ring.push(row);
        }
    }

    ROWS.fetch_add(rows as u64, Relaxed);
    tracks.retain(|track| track.seen + 2 * hz > tick);

    (rows, busy_ticks)
}

#[cfg(test)]
mod tests;
