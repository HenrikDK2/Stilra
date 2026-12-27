use super::{ROLLUP_EVERY, Track};
use crate::resources::{Row, Source, drm, procfs};
use std::fs;

pub(super) fn measure(track: &mut Track, now: u64, heavy_n: u64, heavy: bool) -> Row {
    // A client entering the top four between heavy ticks has no cached baseline.
    let promoted = track
        .last
        .as_ref()
        .is_some_and(|row| matches!(row.source, Source::Client))
        && !matches!(track.source, Source::Client);
    let baseline = track.last.is_none() || promoted;
    let heavy = heavy || baseline;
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
        pss_mono_ns: 0,
        split_valid: false,
        pss_anon: 0,
        pss_file: 0,
        pss_shmem: 0,
        drm: drm::Sample::default(),
    });
    row.mono_ns = now;
    row.source = track.source;
    if matches!(row.source, Source::Client) {
        row.pss_mono_ns = 0;
        row.voluntary = 0;
        row.involuntary = 0;
    }
    row.stat = track.stat;
    row.heavy = heavy;

    // Per-thread status reads dominate a tick's cost: 1 Hz only for our own processes.
    // Multi-threaded clients (e.g. browsers) can hold 100+ threads and skip status walks.
    if heavy && !matches!(track.source, Source::Client) {
        let (mut voluntary, mut involuntary) = (0, 0);
        let mut buffer = [0; 2048];
        let mut storage = [0; 96];

        // PERF: single-threaded processes have only tid == pid; skip /proc/{pid}/task read_dir.
        if track.stat.threads <= 1 {
            let path = procfs::path(&mut storage, format_args!("/proc/{}/status", track.pid));
            let bytes = procfs::read(path, &mut buffer);
            (voluntary, involuntary) = procfs::switches(bytes);
        } else {
            track.tids.clear();
            let task_dir = procfs::path(&mut storage, format_args!("/proc/{}/task", track.pid));
            if let Ok(entries) = fs::read_dir(task_dir) {
                track.tids.extend(
                    entries
                        .flatten()
                        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()),
                );
            }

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
        }

        row.voluntary = voluntary;
        row.involuntary = involuntary;
    }

    if heavy {
        heavy_fields(track, &mut row, baseline || heavy_n % ROLLUP_EVERY == 1);
    }

    track.last = Some(row);

    row
}

fn heavy_fields(track: &mut Track, row: &mut Row, rollup_due: bool) {
    let mut buffer = [0; 2048];
    let mut storage = [0; 96];

    // smaps_rollup walks every VMA: ~2.2 ms for the vulkan wm (25 threads, driver mappings) vs
    // 0.05-0.4 ms elsewhere, and 80% of a heavy tick. Take it every `ROLLUP_EVERY` heavy ticks and
    // keep the last PSS split in between; RSS stays fresh from `statm`.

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
        row.pss_mono_ns = if rollup.pss_valid { row.mono_ns } else { 0 };
        row.split_valid = rollup.split_valid;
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
