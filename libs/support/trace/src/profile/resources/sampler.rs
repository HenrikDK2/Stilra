//! The sampler thread: one wake per tick, no per-tick heap growth after warm-up.
use super::{
    CLIENTS, COMPONENTS, CPU_NS, RING, ROWS, RUNNING, Row, Source, TICKS,
    procfs::{self, Stat, Tag},
};
use std::{fs, os::unix::ffi::OsStrExt, sync::atomic::Ordering::Relaxed, time::Duration};
use stilra_sys::time::monotonic_ns;

const TOP_CLIENTS: usize = 4;
const SECOND: u64 = 1_000_000_000;

struct Track {
    pid: u32,
    source: Source,
    stat: Stat,
    ema: u64,
    seen: u64,
    tids: Vec<u32>,
    drm_fds: Vec<u32>,
    last: Option<Row>,
}

#[derive(Default)]
struct Pids {
    components: Vec<u32>,
    clients: Vec<u32>,
}

fn thread_cpu_ns() -> u64 {
    let mut buffer = [0; 128];
    let text = procfs::read(
        std::path::Path::new("/proc/thread-self/schedstat"),
        &mut buffer,
    );
    text.split(|byte| *byte == b' ').next().map_or(0, |digits| {
        std::str::from_utf8(digits)
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(0)
    })
}

pub(super) fn run(hz: u64) {
    let mut tracks: Vec<Track> = Vec::with_capacity(64);
    let mut pids = Pids::default();
    let period = SECOND / hz;
    let mut next = monotonic_ns();
    let mut tick = 0;

    while RUNNING.load(Relaxed) {
        let now = monotonic_ns();
        step(&mut tracks, &mut pids, now, tick, hz);
        TICKS.fetch_add(1, Relaxed);
        CPU_NS.store(thread_cpu_ns(), Relaxed);
        tick += 1;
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
        drm_fds: Vec::new(),
        last: None,
    });
    tracks.last_mut().unwrap()
}

fn step(tracks: &mut Vec<Track>, pids: &mut Pids, now: u64, tick: u64, hz: u64) {
    let heavy = tick.is_multiple_of(hz);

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
        track.ema = if fresh {
            0
        } else {
            track.ema / 4 * 3 + spent * 100
        };
        track.stat = stat;
        track.seen = tick + 1;

        if matches!(source, Source::Client) && count < clients.len() {
            clients[count] = (track.ema, tracks.iter().position(|t| t.pid == pid).unwrap());
            count += 1;
        }
    }

    clients[..count].sort_unstable_by_key(|client| std::cmp::Reverse(client.0));
    let mut chosen = [usize::MAX; TOP_CLIENTS];

    for (slot, client) in chosen
        .iter_mut()
        .zip(clients[..count].iter().filter(|c| c.0 > 0))
    {
        *slot = client.1;
    }

    let mut rows = 0;

    for (index, track) in tracks.iter_mut().enumerate() {
        let wanted = track.seen == tick + 1
            && (!matches!(track.source, Source::Client) || chosen.contains(&index));

        if wanted {
            let row = measure(track, now, tick, hz, heavy);
            RING.lock().unwrap().push(row);
            rows += 1;
        }
    }

    ROWS.fetch_add(rows, Relaxed);
    tracks.retain(|track| track.seen + 2 * hz > tick);
}

fn measure(track: &mut Track, now: u64, tick: u64, hz: u64, heavy: bool) -> Row {
    let detailed = heavy || !matches!(track.source, Source::Client);
    let mut row = track.last.unwrap_or(Row {
        mono_ns: now,
        pid: track.pid,
        source: track.source,
        heavy: false,
        stat: track.stat,
        voluntary: 0,
        involuntary: 0,
        rss: 0,
        pss: 0,
        pss_anon: 0,
        pss_file: 0,
        pss_shmem: 0,
        engines: [(Tag::default(), 0); 2],
        memory: [(Tag::default(), 0); 2],
    });
    row.mono_ns = now;
    row.source = track.source;
    row.stat = track.stat;
    row.heavy = heavy;

    if detailed {
        if heavy {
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
        heavy_fields(track, &mut row, tick, hz);
    }

    track.last = Some(row);
    row
}

fn heavy_fields(track: &mut Track, row: &mut Row, tick: u64, hz: u64) {
    let mut buffer = [0; 2048];
    let mut storage = [0; 96];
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

    if tick.is_multiple_of(hz * 5) || track.drm_fds.is_empty() && tick < hz {
        track.drm_fds.clear();

        if let Ok(entries) = fs::read_dir(format!("/proc/{}/fd", track.pid)) {
            for entry in entries.flatten() {
                if fs::read_link(entry.path()).is_ok_and(|target| target.starts_with("/dev/dri/"))
                    && let Some(fd) = entry.file_name().to_str().and_then(|fd| fd.parse().ok())
                {
                    track.drm_fds.push(fd);
                }
            }
        }
    }

    drm(track, row);
}

fn add(slots: &mut [(Tag, u64); 2], key: &[u8], value: u64) {
    let tag = Tag::new(key);

    if let Some(slot) = slots.iter_mut().find(|slot| slot.0.as_bytes() == key) {
        slot.1 += value;
    } else if let Some(slot) = slots.iter_mut().find(|slot| slot.0.as_bytes().is_empty()) {
        *slot = (tag, value);
    }
}

fn drm(track: &Track, row: &mut Row) {
    row.engines = [(Tag::default(), 0); 2];
    row.memory = [(Tag::default(), 0); 2];
    let mut clients = [0u64; 8];
    let mut seen = 0;
    let mut buffer = [0; 4096];
    let mut storage = [0; 96];

    for fd in &track.drm_fds {
        let path = procfs::path(
            &mut storage,
            format_args!("/proc/{}/fdinfo/{fd}", track.pid),
        );
        let bytes = procfs::read(path, &mut buffer);
        let client = bytes
            .split(|byte| *byte == b'\n')
            .filter_map(procfs::drm_line)
            .find(|line| line.0 == b"drm-client-id")
            .map(|line| line.1);

        // A duplicated descriptor reports the same client counters.
        let Some(client) = client.filter(|client| !clients[..seen].contains(client)) else {
            continue;
        };

        if seen < clients.len() {
            clients[seen] = client;
            seen += 1;
        }

        for (key, value, unit) in bytes
            .split(|byte| *byte == b'\n')
            .filter_map(procfs::drm_line)
        {
            if key.starts_with(b"drm-engine-") && unit == b"ns" {
                add(&mut row.engines, key, value);
            } else if key.starts_with(b"drm-memory-") || key.starts_with(b"drm-resident-") {
                add(&mut row.memory, key, procfs::drm_bytes(value, unit));
            }
        }
    }
}
