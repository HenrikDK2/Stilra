//! Extra files a profile dump carries: resources, overhead, memory snapshot and identities.
use crate::{State, capture::policy::Origin};
use std::{
    collections::BTreeMap,
    io::{self, Write},
};
use stilra_trace::profile::{self, Snapshot, json_string, resources};
use wayland_server::Resource;

/// Publish live client pids so the resource sampler can cover them. Rate limited.
pub(super) fn publish_clients(state: &State) {
    thread_local! {
        static LAST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    let now = stilra_sys::time::monotonic_ns();

    if !profile::enabled() || now.saturating_sub(LAST.get()) < 1_000_000_000 {
        return;
    }

    LAST.set(now);
    let mut pids: Vec<u32> = state
        .surfaces
        .iter()
        .filter_map(|surface| {
            if surface.xwindow.is_some() && surface.xpid != 0 {
                return Some(surface.xpid);
            }

            surface.obj.client()?.get_data::<Origin>()?.pid
        })
        .collect();
    pids.sort_unstable();
    pids.dedup();
    resources::set_clients(&pids);
}

fn role(surface: &crate::state::Surface) -> String {
    if surface.lock.is_some() {
        "lock".into()
    } else if surface.layer.is_some() {
        format!("layer:{}", surface.layer_namespace)
    } else if surface.top.is_some() {
        "toplevel".into()
    } else if surface.popup.is_some() || surface.ime_popup.is_some() {
        "popup".into()
    } else if surface.sub.is_some() {
        "subsurface".into()
    } else if surface.cursor_pixels.is_some() {
        "cursor".into()
    } else {
        "other".into()
    }
}

fn optional(out: &mut impl Write, value: Option<u64>) -> io::Result<()> {
    match value {
        Some(value) => write!(out, "{value}"),
        None => out.write_all(b"null"),
    }
}

/// `surfaces.identity.json`: no titles, only role, app id and owning process.
pub(super) fn identities(out: &mut impl Write, state: &State) -> io::Result<()> {
    out.write_all(br#"{"surfaces":["#)?;

    for (index, surface) in state.surfaces.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        let origin = surface.obj.client().and_then(|client| {
            client
                .get_data::<Origin>()
                .map(|o| (o.pid, o.process_start_ticks, o.exe.clone()))
        });
        let (pid, ticks, exe) = origin.unwrap_or_default();
        let pid = if surface.xwindow.is_some() && surface.xpid != 0 {
            Some(surface.xpid)
        } else {
            pid
        };
        write!(out, r#"{{"id":{},"app_id":"#, surface.id)?;
        let app_id = surface.app_id.as_deref().filter(|name| !name.is_empty());

        match app_id {
            Some(name) => json_string(out, name)?,
            None => out.write_all(b"null")?,
        }

        out.write_all(br#","role":"#)?;
        json_string(out, &role(surface))?;
        out.write_all(br#","pid":"#)?;
        optional(out, pid.map(u64::from))?;
        out.write_all(br#","exe":"#)?;
        let base = exe.rsplit('/').next().filter(|name| !name.is_empty());

        match base {
            Some(name) => json_string(out, name)?,
            None => out.write_all(b"null")?,
        }

        out.write_all(br#","process_start_ticks":"#)?;
        optional(out, ticks)?;
        out.write_all(b"}")?;
    }

    out.write_all(b"]}\n")
}

fn kib(rollup: &str, key: &str) -> Option<u64> {
    rollup.lines().find_map(|line| {
        line.strip_prefix(key)?
            .strip_prefix(':')?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

/// `memory.snapshot.json`: the latest tracked allocation counters plus heap totals.
pub(super) fn memory_snapshot(out: &mut impl Write, recording: &Snapshot) -> io::Result<()> {
    let samples = recording.samples();
    let mut marks = samples
        .iter()
        .rev()
        .filter(|sample| sample.name == "memory:Sample");
    let last = marks.next().map_or(u64::MAX, |sample| sample.timestamp_ns);
    let before = marks.next().map_or(0, |sample| sample.timestamp_ns);
    let mut latest: BTreeMap<(&str, u64), [u64; 4]> = BTreeMap::new();

    for sample in samples.iter().filter(|sample| {
        sample.counter
            && sample.name.starts_with("memory:")
            && sample.name != "memory:Sample"
            && sample.timestamp_ns > before
            && sample.timestamp_ns <= last
    }) {
        latest.insert((sample.name, sample.args[1]), sample.args);
    }

    write!(
        out,
        r#"{{"mono_ns":{},"categories":["#,
        stilra_sys::time::monotonic_ns()
    )?;
    let mut holders: BTreeMap<u64, (Vec<&str>, u64)> = BTreeMap::new();

    for (index, ((name, id), args)) in latest.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"name":"#)?;
        json_string(out, name)?;
        write!(
            out,
            r#","bytes":{},"surface_id":{id},"width":{},"height":{}}}"#,
            args[0], args[2], args[3]
        )?;

        if name.starts_with("memory:Surface ") && *id != 0 {
            let entry = holders.entry(*id).or_default();
            entry.0.push(name);
            entry.1 += args[0];
        }
    }

    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    write!(
        out,
        r#"],"heap":{{"rss_kib":{},"pss_kib":{},"pss_anon_kib":{},"pss_file_kib":{},"pss_shmem_kib":{}}},"surfaces":["#,
        kib(&rollup, "Rss").unwrap_or(0),
        kib(&rollup, "Pss").unwrap_or(0),
        kib(&rollup, "Pss_Anon").unwrap_or(0),
        kib(&rollup, "Pss_File").unwrap_or(0),
        kib(&rollup, "Pss_Shmem").unwrap_or(0)
    )?;

    for (index, (id, (names, bytes))) in holders.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(out, r#"{{"id":{id},"holders":["#)?;

        for (position, name) in names.iter().enumerate() {
            if position != 0 {
                out.write_all(b",")?;
            }

            json_string(out, name)?;
        }

        write!(
            out,
            r#"],"duplicated":{},"bytes":{bytes}}}"#,
            names.len() > 1
        )?;
    }

    out.write_all(b"]}\n")
}

/// `profiler.json`: what the profiler itself costs.
pub(super) fn overhead(out: &mut impl Write, recording: &Snapshot) -> io::Result<()> {
    let cost = resources::overhead();
    let (reserved, resident, occupied) = profile::ring_bytes();
    let percent = if cost.elapsed_ns == 0 {
        0.0
    } else {
        100.0 * cost.cpu_ns as f64 / cost.elapsed_ns as f64
    };
    writeln!(
        out,
        r#"{{"resource_sampler":{{"hz":{},"window_s":{},"ticks":{},"rows":{},"cpu_ns":{},"elapsed_ns":{},"cpu_percent":{percent:.4},"ring_bytes_reserved":{},"ring_bytes_resident":{}}},"trace_rings":{{"reserved_bytes":{reserved},"resident_bytes":{resident},"occupied_bytes":{occupied},"overwritten":{}}}}}"#,
        cost.hz,
        resources::WINDOW_S,
        cost.ticks,
        cost.rows,
        cost.cpu_ns,
        cost.elapsed_ns,
        cost.ring_reserved,
        cost.ring_resident,
        recording.overwritten()
    )
}
