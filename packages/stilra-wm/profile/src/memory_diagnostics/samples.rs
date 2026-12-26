//! Observed periodic peaks use whole sampling windows contained in a phase.

use super::checkpoint::{Identity, Window, identity, uint, window};
use crate::json::Value;
use crate::obj;

fn resident(process: &Value, read: Window) -> Option<u64> {
    let coverage = &process["gpu_fdinfo"];
    if !coverage.is_null() {
        if coverage["status"].s() != "complete" {
            return None;
        }

        let observed = window(coverage, "observed_ns", "sample_end_ns")?;
        if observed.start < read.start || observed.end > read.end {
            return None;
        }
    }

    let mut values = process["gpu_memory_bytes"]
        .as_dict()?
        .iter()
        .filter(|(key, _)| key.ends_with("/drm-resident-vram"))
        .map(|(_, value)| uint(value));
    let first = values.next()??;
    values.try_fold(first, |sum, value| sum.checked_add(value?))
}

pub(super) fn peak(samples: &[Value], phase: Window, expected: Option<Identity>) -> Value {
    let mut rows = Vec::new();
    let mut vram = Vec::new();
    let mut excluded = 0;
    let mut missing_time = 0;
    let mut missing_pss = 0;
    let mut wrong_identity = 0;
    for sample in samples {
        let Some(stamp) = uint(&sample["mono_ns"]) else {
            missing_time += 1;
            continue;
        };
        let Some(read) = window(sample, "mono_ns", "sample_end_mono_ns") else {
            missing_time += usize::from((phase.start..=phase.end).contains(&stamp));
            continue;
        };
        if read.end <= phase.start || read.start >= phase.end {
            continue;
        }
        if read.start < phase.start || read.end > phase.end {
            excluded += 1;
            continue;
        }
        let Some(expected) = expected else { continue };
        let candidates: Vec<_> = sample["processes"]
            .items()
            .iter()
            .filter(|process| uint(&process["pid"]) == Some(expected.pid))
            .collect();
        let [process] = candidates.as_slice() else {
            wrong_identity += 1;
            continue;
        };
        if identity(process, "started") != Some(expected) {
            wrong_identity += 1;
            continue;
        }

        if let Some(bytes) = resident(process, read) {
            vram.push((read.end, bytes));
        }

        if let Some(pss) = uint(&process["pss_kib"]) {
            rows.push((read, pss));
        } else {
            missing_pss += 1;
        }
    }
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by_key(|(read, _)| read.start);
    let observed = rows.iter().max_by_key(|(_, pss)| pss);
    let leading = rows.first().map(|(read, _)| read.start - phase.start);
    let (mut covered_end, mut max_gap) = (phase.start, 0);
    for (read, _) in &rows {
        max_gap = max_gap.max(read.start.saturating_sub(covered_end));
        covered_end = covered_end.max(read.end);
    }
    let trailing = observed.map(|_| phase.end - covered_end);
    max_gap = max_gap.max(phase.end - covered_end);
    obj! {
           "status" => if observed.is_some() { "observed" } else { "unavailable" },
    "vram"=>obj!{"samples"=>vram.len(),"peak_bytes"=>vram.iter().map(|(_,bytes)|*bytes).max(),
    "end_bytes"=>vram.iter().max_by_key(|(end,_)|*end).map(|(_,bytes)|*bytes)},
           "peak_kib" => observed.map(|(_, pss)| *pss),
           "peak_start_ns" => observed.map(|(read, _)| read.start),
           "peak_end_ns" => observed.map(|(read, _)| read.end),
           "sample_count" => rows.len(),
           "leading_gap_ns" => leading,
           "trailing_gap_ns" => trailing,
           "max_gap_ns" => max_gap,
           "boundary_excluded" => excluded,
           "missing_sample_window" => missing_time,
           "missing_pss" => missing_pss,
           "identity_excluded" => wrong_identity,
           "basis" => "Whole periodic read windows inside the phase; unobserved gaps can hide a higher peak.",
       }
}
