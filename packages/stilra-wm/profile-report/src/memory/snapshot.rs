//! Full-dump memory evidence. Preserve legacy values and expose their distinct read windows.
use super::{BeforeCopy, ProcessMaps, Window, kib};
use std::{
    collections::BTreeMap,
    io::{self, Write},
};
use stilra_log::StallGuard;
use stilra_trace::profile::{Snapshot, json_string};

use crate::gauges::clients::{self, Reading};

type Gauges = BTreeMap<(&'static str, u64), [u64; 4]>;
type Holders = BTreeMap<u64, (Vec<&'static str>, u64)>;

fn latest(recording: &Snapshot) -> Gauges {
    latest_samples(recording.samples())
}

fn latest_samples(samples: &[stilra_trace::profile::Sample]) -> Gauges {
    let mut marks = samples
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, sample)| sample.name == "memory:Sample")
        .map(|(index, _)| index);
    let end = marks.next().unwrap_or(samples.len());
    let start = marks.next().map_or(0, |i| i + 1);
    samples[start..end]
        .iter()
        .filter(|sample| sample.counter && sample.name.starts_with("memory:"))
        .map(|sample| ((sample.name, sample.args[1]), sample.args))
        .collect()
}

fn categories(out: &mut impl Write, latest: &Gauges) -> io::Result<Holders> {
    let mut holders = Holders::new();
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
        if name.starts_with("memory:Surface ") && *id != 0 && args[0] != 0 {
            let entry = holders.entry(*id).or_default();
            entry.0.push(name);
            entry.1 += args[0];
        }
    }
    Ok(holders)
}

fn surfaces(out: &mut impl Write, holders: &Holders) -> io::Result<()> {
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
    out.write_all(b"]")
}

/// Every surface gauge of the capture, numbered by the `memory:Sample` window it was read in.
fn readings(recording: &Snapshot) -> Vec<Reading> {
    let mut window = 0;
    let mut readings = Vec::new();

    for sample in recording.samples() {
        if sample.name == "memory:Sample" {
            window += 1;
        } else if sample.counter && sample.name.starts_with("memory:Surface ") {
            readings.push(Reading {
                sample: window,
                surface: sample.args[1],
                bytes: sample.args[0],
            });
        }
    }

    readings
}

/// `client_types` maps a surface id to its client type (app id, else executable).
pub fn write(
    out: &mut impl Write,
    recording: &Snapshot,
    maps: &ProcessMaps,
    gauges: Option<Window>,
    before_copy: &BeforeCopy,
    client_types: &BTreeMap<u64, String>,
) -> io::Result<()> {
    let _stall = StallGuard::start("profile", "memory-snapshot", 250);
    let latest = latest(recording);
    write!(
        out,
        r#"{{"page_size":{},"mono_ns":{},"categories":["#,
        stilra_sys::memory::page_size(),
        stilra_sys::time::monotonic_ns()
    )?;
    let holders = categories(out, &latest)?;
    let heap_start = stilra_sys::time::monotonic_ns();
    let rollup = super::read_proc("/proc/self/smaps_rollup");
    let heap_window = Window::since(heap_start);
    write!(
        out,
        concat!(
            r#"],"heap":{{"rss_kib":{},"pss_kib":{},"pss_anon_kib":{},"#,
            r#""pss_file_kib":{},"pss_shmem_kib":{}}},"surfaces":["#
        ),
        kib(&rollup, "Rss").unwrap_or(0),
        kib(&rollup, "Pss").unwrap_or(0),
        kib(&rollup, "Pss_Anon").unwrap_or(0),
        kib(&rollup, "Pss_File").unwrap_or(0),
        kib(&rollup, "Pss_Shmem").unwrap_or(0)
    )?;
    surfaces(out, &holders)?;
    out.write_all(b",")?;
    clients::write(out, &clients::peaks(&readings(recording), client_types))?;
    out.write_all(br#","late_heap":"#)?;
    super::process::write_rollup(out, &rollup)?;
    let [kernel, allocator, heap_sites] = super::write_process(out, maps)?;
    out.write_all(br#","pre_copy":"#)?;
    before_copy.write(out)?;
    before_copy.write_identity(out)?;
    super::write_windows(
        out,
        &[
            ("gauges", gauges),
            ("kernel", Some(kernel)),
            ("heap_rollup", Some(heap_window)),
            ("allocator", Some(allocator)),
            ("heap_sites", Some(heap_sites)),
        ],
    )?;
    out.write_all(b"}\n")
}

#[test]
fn tied_marks_bound_last_complete_snapshot() {
    let samples = [
        "memory:Old",
        "memory:Sample",
        "memory:New",
        "memory:Sample",
        "memory:Partial",
    ]
    .map(|name| stilra_trace::profile::Sample {
        name,
        timestamp_ns: 1,
        args: [42, 0, 0, 0],
        thread: 1,
        duration_ns: None,
        counter: true,
    });
    assert_eq!(
        latest_samples(&samples).keys().copied().collect::<Vec<_>>(),
        [("memory:New", 0)]
    );
}
