//! Resource and texture checks of the churn benchmark.

use super::resources::fields;
use super::session::TraceEvent;
use crate::common::Result;
use regex_lite::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

pub const WARMUP_CYCLES: usize = 3;
const PSS_TOLERANCE_KIB: i64 = 3072;
const SETTLE_WAIT: Duration = Duration::from_millis(3500);
const SETTLE_SAMPLES: usize = 7;
const SETTLE_INTERVAL: Duration = Duration::from_millis(30);

pub type Descriptors = BTreeMap<String, String>;
type Changed<'a> = Vec<(&'a String, &'a String)>;

pub fn resources(pid: u32) -> Result<(Descriptors, i64)> {
    let mut descriptors = Descriptors::new();
    let entries = fs::read_dir(format!("/proc/{pid}/fd")).map_err(|e| e.to_string())?;

    for entry in entries.flatten() {
        if let Ok(target) = fs::read_link(entry.path()) {
            descriptors.insert(
                entry.file_name().to_string_lossy().into_owned(),
                target.display().to_string(),
            );
        }
    }

    let memory = fields(Path::new(&format!("/proc/{pid}/smaps_rollup")))?;

    Ok((descriptors, memory.get("Pss").copied().unwrap_or(0)))
}

/// Resources of each of `pids` once the cycle's transient work settled.
///
/// The compositor keeps a staging spare per texture for 3 s after its last commit
/// (`SPARE_NS` in sys-vulkan's commit pool) and frees it on an idle timer, so a sample
/// within that window reads one buffer (8 MiB at 1080p) more than one after it. Waiting
/// past it, then taking the median of several samples, measures what a cycle retains
/// rather than where the sampling instant fell.
pub fn settled(pids: &[u32]) -> Result<Vec<(Descriptors, i64)>> {
    sleep(SETTLE_WAIT);
    let mut samples: Vec<Vec<(Descriptors, i64)>> = vec![Vec::new(); pids.len()];

    for index in 0..SETTLE_SAMPLES {
        if index > 0 {
            sleep(SETTLE_INTERVAL);
        }

        for (pid, list) in pids.iter().zip(&mut samples) {
            list.push(resources(*pid)?);
        }
    }

    let median = |mut list: Vec<(Descriptors, i64)>| {
        let mut memory: Vec<i64> = list.iter().map(|(_, pss)| *pss).collect();

        if memory.iter().any(|pss| *pss != memory[0]) {
            eprintln!("Churn settle: PSS KiB={memory:?}");
        }

        memory.sort_unstable();
        list.sort_by_key(|(descriptors, _)| descriptors.len());
        let (descriptors, _) = list.swap_remove(SETTLE_SAMPLES / 2);

        (descriptors, memory[SETTLE_SAMPLES / 2])
    };

    Ok(samples.into_iter().map(median).collect())
}

/// Vulkan texture counts after each cycle must settle after the warmup. The compositor
/// samples them after reaping a completed frame, so textures the frame itself dropped are
/// gone and any count above the warmup is held across frames.
pub fn check_textures(trace: &[TraceEvent], ends: &[i64]) -> Result<()> {
    let events: Vec<(i64, i64, i64)> = trace
        .iter()
        .filter(|event| event.name == "vk-textures")
        .filter_map(|event| {
            let mut counts = event.arg.split_whitespace().filter_map(|word| {
                word.split_once('=')
                    .and_then(|(_, number)| number.parse::<i64>().ok())
            });

            Some((event.stamp, counts.next()?, counts.next()?))
        })
        .collect();

    if events.is_empty() {
        // Older binaries in an A/B run do not emit these diagnostic events.
        eprintln!("Churn Vulkan texture counts unavailable");

        return Ok(());
    }

    let mut samples = Vec::new();

    for pair in ends.windows(2) {
        let index = events.partition_point(|event| event.0 <= pair[1]);
        let last = index.checked_sub(1).map(|i| events[i]);

        match last {
            Some((stamp, cached, retired)) if stamp > pair[0] => samples.push((cached, retired)),
            _ => return Err("churn cycle did not submit a Vulkan frame".into()),
        }
    }

    eprintln!("Churn Vulkan textures (cached, retired): {samples:?}");
    let (warm_cached, warm_retired) = samples[WARMUP_CYCLES - 1];

    if samples[WARMUP_CYCLES..]
        .iter()
        .any(|(cached, retired)| *cached > warm_cached || *retired > warm_retired)
    {
        return Err("Vulkan retained textures after churn".into());
    }

    Ok(())
}

/// Descriptors `last` has and `first` lacks, and the reverse.
pub fn changes<'a>(first: &'a Descriptors, last: &'a Descriptors) -> (Changed<'a>, Changed<'a>) {
    let missing = |from: &'a Descriptors, other: &'a Descriptors| {
        from.iter()
            .filter(|(k, v)| other.get(*k) != Some(*v))
            .collect()
    };

    (missing(last, first), missing(first, last))
}

pub fn report(name: &str, samples: &[(Descriptors, i64)]) -> Result<()> {
    let counts: Vec<usize> = samples.iter().map(|(d, _)| d.len()).collect();
    let memory: Vec<i64> = samples.iter().map(|(_, m)| *m).collect();
    eprintln!("Churn {name}: fd={counts:?}, PSS KiB={memory:?}");
    let mut targets: BTreeMap<String, usize> = BTreeMap::new();
    let strip = Regex::new(r":\[\d+\]$").map_err(|e| e.to_string())?;

    for target in samples[0].0.values() {
        *targets
            .entry(strip.replace(target, "").into_owned())
            .or_default() += 1;
    }

    eprintln!("Churn {name}: first-cycle FD targets={targets:?}");
    let (added, removed) = changes(&samples[0].0, &samples[samples.len() - 1].0);
    eprintln!("Churn {name}: descriptors added={added:?}, removed={removed:?}");
    let descriptors = counts[..WARMUP_CYCLES].iter().max().copied().unwrap_or(0);
    let baseline = memory[..WARMUP_CYCLES].iter().max().copied().unwrap_or(0);
    let grew = counts.iter().any(|c| *c > descriptors)
        || memory.iter().any(|m| *m > baseline + PSS_TOLERANCE_KIB);

    if grew {
        return Err(format!("{name} retained resources after churn"));
    }

    Ok(())
}
