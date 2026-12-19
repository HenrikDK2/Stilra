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
use stilra_sys::time::monotonic_ns;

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

fn track_for(tracks: &mut Vec<Track>, pid: u32, source: Source) -> &mut Track {
    if let Some(index) = tracks.iter().position(|track| track.pid == pid) {
        tracks[index].source = source;
        return &mut tracks[index];
    }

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

    tracks.last_mut().unwrap()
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
    let mut clients = [(0u64, usize::MAX); 64];
    let mut count = 0;

    for (pid, source) in targets.by_ref() {
        let bytes = procfs::read(
            procfs::path(&mut path, format_args!("/proc/{pid}/stat")),
            &mut buffer,
        );
        let track = track_for(tracks, pid, source);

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

        if matches!(source, Source::Client) && count < clients.len() {
            // perf-ok: small bounded `tracks`; linear scan beats building an index
            clients[count] = (track.ema, tracks.iter().position(|t| t.pid == pid).unwrap());
            count += 1;
        }
    }

    clients[..count].sort_unstable_by_key(|client| std::cmp::Reverse(client.0));
    let mut chosen = [usize::MAX; TOP_CLIENTS];

    for (slot, client) in chosen.iter_mut().zip(clients[..count].iter()) {
        *slot = client.1;
    }

    let mut rows = 0;

    for (index, track) in tracks.iter_mut().enumerate() {
        let wanted = track.seen == tick + 1
            && (!matches!(track.source, Source::Client) || chosen.contains(&index));

        if wanted {
            let row = measure(track, now, heavy_n, heavy);
            RING.lock().unwrap().push(row);
            rows += 1;
        }
    }

    ROWS.fetch_add(rows, Relaxed);
    tracks.retain(|track| track.seen + 2 * hz > tick);

    (rows as usize, busy_ticks)
}

fn measure(track: &mut Track, now: u64, heavy_n: u64, heavy: bool) -> Row {
    let mut row = track.last.unwrap_or(Row {
        mono_ns: now,
        pid: track.pid,
        source: track.source,
        heavy: false,
        tick_cpu_ns: 0,
        stat: track.stat,
        voluntary: 0,
        involuntary: 0,
        rss: 0,
        pss: 0,
        pss_anon: 0,
        pss_file: 0,
        pss_shmem: 0,
        drm: drm::Sample::default(),
    });
    row.mono_ns = now;
    row.source = track.source;
    row.stat = track.stat;
    row.heavy = heavy;

    // Per-thread status reads dominate a tick's cost: 1 Hz only; light ticks reuse the last row.
    if heavy {
        {
            track.tids.clear();

            if let Ok(entries) = fs::read_dir(format!("/proc/{}/task", track.pid)) {
                track.tids.extend(
                    entries
                        .flatten()
                        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()),
                );
            }
        }

        let (mut voluntary, mut involuntary) = (0, 0);
        let mut buffer = [0; 2048];
        let mut storage = [0; 96];

        for tid in &track.tids {
            let path = procfs::path(
                &mut storage,
                format_args!("/proc/{}/task/{tid}/status", track.pid),
            );
            let bytes = procfs::read(path, &mut buffer);
            let (v, i) = procfs::switches(bytes);
            voluntary += v;
            involuntary += i;
        }

        row.voluntary = voluntary;
        row.involuntary = involuntary;
    }

    if heavy {
        heavy_fields(track, &mut row, heavy_n);
    }

    track.last = Some(row);

    row
}

fn heavy_fields(track: &mut Track, row: &mut Row, heavy_n: u64) {
    let mut buffer = [0; 2048];
    let mut storage = [0; 96];

    // smaps_rollup walks every VMA: ~2.2 ms for the vulkan wm (25 threads, driver mappings) vs
    // 0.05-0.4 ms elsewhere, and 80% of a heavy tick. Take it every `ROLLUP_EVERY` heavy ticks and
    // keep the last PSS split in between; RSS stays fresh from `statm`.
    let rollup_due = heavy_n % ROLLUP_EVERY == 1 || row.pss == 0;

    if matches!(track.source, Source::Client) || !rollup_due {
        // Clients: RSS from `statm` (cheap); the PSS breakdown stays with our own processes.
        let statm = procfs::read(
            procfs::path(&mut storage, format_args!("/proc/{}/statm", track.pid)),
            &mut buffer,
        );
        row.rss = procfs::statm_rss_kib(statm);
    } else {
        let rollup = procfs::rollup(procfs::read(
            procfs::path(
                &mut storage,
                format_args!("/proc/{}/smaps_rollup", track.pid),
            ),
            &mut buffer,
        ));
        row.rss = rollup.rss;
        row.pss = rollup.pss;
        row.pss_anon = rollup.anon;
        row.pss_file = rollup.file;
        row.pss_shmem = rollup.shmem;
    }

    track.drm_heavy = track.drm_heavy.wrapping_add(1);
    track
        .drm_fds
        .refresh_if_due(track.pid, row.mono_ns, track.drm_heavy);
    row.drm = drm::read(track.pid, &track.drm_fds, row.mono_ns);
}

#[cfg(test)]
mod tests;
