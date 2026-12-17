//! Sampled live heap by call site for a component dump: `<component>-<pid>.heap.json`.
//!
//! The format matches the `heap_sites` and `modules` members of the wm `memory.snapshot.json`,
//! so one symboliser serves every process.
use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use stilra_sys_profiling::heap_profile;

use super::json_string;

const SITES: usize = 250;

/// Start the sampler under the startup rule: `STILRA_PROFILE=1` or an explicit
/// `STILRA_HEAP_SAMPLE_KIB`. Ordinary sessions keep it off. Safe to call repeatedly.
pub fn start_from_environment() {
    if heap_profile::enabled() {
        return;
    }

    if std::env::var("STILRA_PROFILE").as_deref() == Ok("1")
        || std::env::var_os("STILRA_HEAP_SAMPLE_KIB").is_some()
    {
        enable();
    }
}

/// Start (or re-arm) the sampler at `kib` mean interval; `0` leaves it as it is.
pub(super) fn apply(kib: usize) {
    if kib != 0 {
        heap_profile::enable(kib << 10);
    }
}

/// Component processes hold little heap and see a short capture, so sample finely (16 KiB mean)
/// unless `STILRA_HEAP_SAMPLE_KIB` says otherwise; `0` keeps the sampler off.
fn enable() {
    let kib = std::env::var("STILRA_HEAP_SAMPLE_KIB")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(16);

    if kib != 0 {
        heap_profile::enable(kib << 10);
    }
}

/// Start the sampler because a capture began (the forwarded `start` command).
pub(super) fn start_capture() {
    if !heap_profile::enabled() {
        enable();
    }
}

/// Write the component's sampled heap and module map as one JSON object.
pub(super) fn write(out: &mut impl Write, component: &str) -> io::Result<()> {
    let snapshot = heap_profile::snapshot();
    out.write_all(br#"{"component":"#)?;
    json_string(out, component)?;
    write!(out, r#","pid":{},"heap_sites":"#, std::process::id())?;
    write_sites(out, &snapshot, heap_profile::enabled())?;
    out.write_all(b",\"modules\":[")?;
    write_modules(out)?;

    out.write_all(b"]}")
}

/// Write the shared heap-site JSON object from an already captured snapshot.
/// Totals include every site; call chains retain the snapshot's first 250 sites.
/// The caller owns sampling and its observation window.
pub fn write_sites(
    out: &mut impl Write,
    snapshot: &heap_profile::Snapshot,
    enabled: bool,
) -> io::Result<()> {
    let mut by_subsystem: BTreeMap<&str, u64> = BTreeMap::new();

    for site in &snapshot.sites {
        *by_subsystem.entry(site.subsystem.name()).or_default() += site.live_bytes;
    }

    write!(
        out,
        concat!(
            r#"{{"enabled":{},"mean_bytes":{},"live_samples":{},"#,
            r#""dropped":{},"running_s":{},"estimated_live_bytes":{},"by_subsystem":{{"#
        ),
        enabled,
        snapshot.mean_bytes,
        snapshot.live_samples,
        snapshot.dropped,
        snapshot.running_s,
        snapshot
            .sites
            .iter()
            .map(|site| site.live_bytes)
            .sum::<u64>()
    )?;

    for (position, (name, bytes)) in by_subsystem.iter().enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        write!(out, r#""{name}":{bytes}"#)?;
    }

    out.write_all(b"},\"sites\":[")?;

    for (position, site) in snapshot.sites.iter().take(SITES).enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        write!(
            out,
            concat!(
                r#"{{"live_bytes":{},"samples":{},"recent_bytes":{},"oldest_age_s":{},"#,
                r#""subsystem":"{}","frames":["#
            ),
            site.live_bytes,
            site.samples,
            site.recent_bytes,
            site.oldest_age_s,
            site.subsystem.name()
        )?;

        for (index, frame) in site.frames.iter().enumerate() {
            if index != 0 {
                out.write_all(b",")?;
            }

            write!(out, r#""{frame:#x}""#)?;
        }

        out.write_all(b"]}")?;
    }

    out.write_all(b"]}")
}

/// Load base and end of every file-backed mapping in this process.
fn write_modules(out: &mut impl Write) -> io::Result<()> {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let mut bases: BTreeMap<&str, (u64, u64)> = BTreeMap::new();

    for line in maps.lines() {
        let mut fields = line.splitn(6, char::is_whitespace);
        let (Some(range), Some(_), Some(offset)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let path = fields.nth(2).map_or("", str::trim);
        let Some((start, end)) = range.split_once('-') else {
            continue;
        };

        let (Ok(start), Ok(end), Ok(offset)) = (
            u64::from_str_radix(start, 16),
            u64::from_str_radix(end, 16),
            u64::from_str_radix(offset, 16),
        ) else {
            continue;
        };

        if !path.starts_with('/') {
            continue;
        }

        let entry = bases.entry(path).or_insert((u64::MAX, 0));

        if offset == 0 {
            entry.0 = entry.0.min(start);
        }

        entry.1 = entry.1.max(end);
    }

    bases.retain(|_, (base, _)| *base != u64::MAX);

    for (position, (path, (base, end))) in bases.iter().enumerate() {
        if position != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"path":"#)?;
        json_string(out, path)?;
        write!(out, r#","base":"{base:#x}","end":"{end:#x}"}}"#)?;
    }

    Ok(())
}
