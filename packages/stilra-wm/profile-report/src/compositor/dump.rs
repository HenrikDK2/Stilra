//! `dump` and `rolling` commands: the loop thread copies, a worker renders and replies.
use super::{evidence, memory};
use crate::{frames, offload};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use wm_profile_glue::{
    control::remember_live_app_ids,
    evidence::{client_types, identities},
    session,
};
use wm_profile_report_api::private;
use wm_state::State;

use stilra_trace::profile;

/// The snapshot is copied from the control thread's lanes at dump time; the remaining copy,
/// sort and render run on the worker, which also answers the request.
struct Deferred {
    pending: Mutex<Option<profile::Pending>>,
    done: OnceLock<profile::Snapshot>,
}

impl Deferred {
    fn get(&self) -> &profile::Snapshot {
        self.done.get_or_init(|| {
            #[expect(clippy::unwrap_used, reason = "no code panics while it holds the lock")]
            let pending = self.pending.lock().unwrap().take();
            pending.map(profile::Pending::finish).unwrap_or_default()
        })
    }
}

pub(super) fn start_dump(
    command: &str,
    state: &State,
    replier: profile::Replier,
) -> io::Result<PathBuf> {
    if command == "dump" {
        dump(None, state, None, replier)
    } else if let Some(directory) = command.strip_prefix("dump ") {
        dump(Some(Path::new(directory)), state, None, replier)
    } else {
        if !profile::enabled() {
            return Err(io::Error::other("profiling is off"));
        }

        let (cutoff, directory) = command["rolling ".len()..]
            .split_once(' ')
            .ok_or_else(|| io::Error::other("expected rolling cutoff directory"))?;
        let cutoff = cutoff.parse().map_err(io::Error::other)?;
        dump(Some(Path::new(directory)), state, Some(cutoff), replier)
    }
}

fn dump(
    directory: Option<&Path>,
    state: &State,
    cutoff: Option<u64>,
    replier: profile::Replier,
) -> io::Result<PathBuf> {
    let directory = match directory {
        Some(path) if path.is_absolute() => path.to_owned(),
        Some(_) => return Err(io::Error::other("profile directory must be absolute")),
        None => {
            let root = stilra_os_api::xdg::state_home()
                .ok_or_else(|| io::Error::other("no state home"))?;
            let timestamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?;
            root.join("stilra/profiles")
                .join(timestamp.as_nanos().to_string())
        }
    };

    let started_ns = stilra_sys::time::monotonic_ns();
    // Kernel observations before any trace copy: here, or the worker's first job.
    let writer = offload::Writer::start()?;
    let (gauges, kernel) = memory::observe_queued(&writer, || memory::sample(state));
    remember_live_app_ids(state);

    // Loop thread: copy only what lives here (private lanes, `State` fields, app ids).
    let mut pending = match cutoff {
        Some(cutoff) => profile::snapshot_since_deferred(cutoff),
        None => profile::snapshot_deferred(),
    };

    let rings = profile::ring_bytes();
    let overwritten = pending.overwritten();
    let outputs = output_names(state);
    let client_types = client_types(state);
    let app_ids = wm_profile_probe::app_ids::snapshot();
    private::create_private_dir(&directory)?;

    // Small renders that need `State` stay on the loop thread, with blocking yields so a
    // realtime budget is never exhausted; everything proportional to the ring runs on the worker.
    writer.rendered(directory.join("session.json"), |out| {
        session::metadata(out, state, &pending)
    })?;
    writer.rendered(directory.join("surfaces.identity.json"), |out| {
        identities(out, state)
    })?;

    // The handler's own span would land in the next capture; put this block in this one.
    pending.backfill_interval("dump-block", started_ns, [0; 4]);

    let shared = Arc::new(Deferred {
        pending: Mutex::new(Some(pending)),
        done: OnceLock::new(),
    });
    let snapshot = Arc::clone(&shared);
    writer.file(directory.join("wm.trace.json"), move |out| {
        snapshot.get().write_chrome(out)
    });
    let snapshot = Arc::clone(&shared);
    writer.file(directory.join("memory.snapshot.json"), move |out| {
        let (before_copy, maps) = kernel
            .get()
            .ok_or_else(|| io::Error::other("no kernel reads"))?;
        memory::write_snapshot(
            out,
            snapshot.get(),
            maps,
            gauges,
            before_copy,
            &client_types,
        )
    });
    writer.file(directory.join("wm.wakeups.json"), move |out| {
        profile::write_wakeups(out, "wm", rings)
    });
    writer.file(directory.join("wm.cpu.json"), move |out| {
        profile::write_cpu_samples(out, "wm")
    });
    writer.file(directory.join("session.recording.json"), |out| {
        profile::write_session_status(out)
    });

    let counts = evidence::capture_gauges(overwritten);
    let samples = queue_recordings(&writer, &directory, cutoff);

    // The dump's loop block up to queueing the worker; also in this capture as `dump-block`.
    let block_ns = stilra_sys::time::monotonic_ns().saturating_sub(started_ns);
    // Write `frames.jsonl` first so `profiler.json` reuses its gauges without a second pass.
    let computed_gauges = Arc::new(OnceLock::new());
    let store_gauges = Arc::clone(&computed_gauges);
    let snapshot = Arc::clone(&shared);
    writer.file(directory.join("frames.jsonl"), move |out| {
        let gauges = frames::write_with_gauges(out, snapshot.get(), &outputs, &app_ids)?;
        #[expect(
            clippy::let_underscore_must_use,
            reason = "only this job sets the cell"
        )]
        let _ = store_gauges.set(gauges);
        Ok(())
    });
    writer.file(directory.join("profiler.json"), move |out| {
        let gauges = computed_gauges
            .get()
            .ok_or_else(|| io::Error::other("no frame gauges"))?;
        let samples = samples
            .get()
            .ok_or_else(|| io::Error::other("no sampler export"))?;
        evidence::overhead(&counts, samples, out, rings, block_ns, gauges)
    });

    let reply = format!("ok {}", directory.display());
    writer.finish_async(move |result| {
        // The dump's snapshot copies and rendered files are the largest transient heap use.
        stilra_sys::memory::release_unused_heap();
        replier.send(&match result {
            Ok(()) => reply,
            Err(error) => format!("error {error}"),
        });
    });

    Ok(directory)
}

type Samples = Arc<OnceLock<Vec<(i64, u64)>>>;

/// Session segments and the sampler ring, written by the worker.
fn queue_recordings(writer: &offload::Writer, directory: &Path, cutoff: Option<u64>) -> Samples {
    // Spilled segments already on disk travel in the dump (hard links) so the zip holds the whole
    // recording even where the trace above covers only the newest samples. A cutoff inside the
    // recording asks for a shorter window and takes none.
    if cutoff.is_none_or(|from| from <= profile::started_ns()) {
        let target = directory.to_owned();
        writer.job(move || profile::link_session_segments(&target).map(drop));
    }

    // The sampler ring (last 30 s) with its per-tick cost. A timed record's collector owns
    // `samples.jsonl` (created before the dump, still open): keep its rows untouched and write
    // ours next to it.
    let from = cutoff.unwrap_or(0);

    let name = if directory.join("samples.jsonl").exists() {
        "profiler.samples.jsonl"
    } else {
        "samples.jsonl"
    };

    let samples = Samples::default();
    let store = Arc::clone(&samples);
    writer.file(directory.join(name), move |out| {
        let mut bytes = Vec::new();
        profile::resources::export(&mut bytes, from)?;
        let rows = crate::gauges::vram::parse_samples(
            std::str::from_utf8(&bytes).map_err(io::Error::other)?,
            std::process::id(),
        );
        std::io::Write::write_all(out, &bytes)?;
        store
            .set(rows)
            .map_err(|_| io::Error::other("duplicate sampler export"))
    });
    samples
}

/// Output ids and names, copied on the loop thread so the render needs no `State`.
fn output_names(state: &State) -> Vec<(u64, String)> {
    state
        .outputs
        .iter()
        .map(|head| (u64::from(head.id), head.name.clone()))
        .collect()
}
