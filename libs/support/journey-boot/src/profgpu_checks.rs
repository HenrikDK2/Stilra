//! Report checks of the `profile-gpu` case.

use crate::profreport::{need, report};
use std::fs;
use std::io;
use stilra_json::Value;

pub(crate) fn named_in<'a>(events: &'a [Value], name: &'a str) -> impl Iterator<Item = &'a Value> {
    events
        .iter()
        .filter(move |event| event.path("name").as_str() == Some(name))
}

pub(crate) fn gpu_checks(directory: &std::path::Path) -> io::Result<()> {
    let data = report(directory, "report.json")?;
    let evidence = report(directory, "gpu.evidence.json")?;
    let trace = report(directory, "wm.trace.json")?;
    let events = trace.path("traceEvents").items();
    need(
        data.path("session.outputs.0.scale").as_f64() == Some(1.15),
        || "the GPU case runs on a 1.15 scale output".into(),
    )?;
    need(
        data.path("evidence.accepted")
            .items()
            .iter()
            .any(|row| row.path("file").as_str() == Some("gpu.evidence.json")),
        || "gpu.evidence.json is not in the accepted evidence index".into(),
    )?;
    need(
        evidence
            .path("coverage.driver_shader_cache.status")
            .as_str()
            == Some("unavailable"),
        || "driver shader cache coverage should be unavailable".into(),
    )?;
    let has = |kind: &str, signal: Option<&str>| {
        named_in(events, kind)
            .any(|event| signal.is_none_or(|key| event.path(&format!("args.{key}")).truthy()))
    };

    for (capability, kind, signal) in [
        ("heap_budget", "gpu-job-memory", None),
        ("fence_signal", "gpu-job-fence", Some("arg1")),
        ("dependency_signal", "gpu-job-dependency", Some("arg2")),
    ] {
        let want = if has(kind, signal) {
            "partial"
        } else {
            "unavailable"
        };
        need(
            evidence
                .path(&format!("coverage.{capability}.status"))
                .as_str()
                == Some(want),
            || format!("{capability} coverage is not {want}"),
        )?;
    }

    let records = evidence.path("records").items();
    let pid = data.path("capture.wm_pid").as_f64();
    let ticks = data.path("capture.process_start_ticks").as_f64();
    need(
        pid.is_some_and(|p| p > 0.) && ticks.unwrap_or(0.0) > 0.0 && !records.is_empty(),
        || "no process identity or evidence records".into(),
    )?;
    need(
        records.iter().all(|row| {
            row.path("pid").as_f64() == pid && row.path("process_start_ticks").as_f64() == ticks
        }),
        || "an evidence record belongs to another process".into(),
    )?;

    for stage in [
        "gpu-job-submit-delay",
        "gpu-job-test-dependency",
        "gpu-test-backdrop",
        "gpu-pipeline-create",
    ] {
        let path = format!("gpu_job_outliers.{stage}");
        let row = data.path(&path);
        need(!row.is_null(), || format!("no outlier row {stage}"))?;
        let site = row.path("args.submit_site").as_str().unwrap_or("");
        need(row.path("submit_id").as_f64().is_some(), || {
            format!("{stage}: no submit id")
        })?;
        need(site.ends_with("hdr::submit (SDR)"), || {
            format!("{stage}: submit site {site:?}")
        })?;
        need(
            row.path("duration_ns").as_f64().unwrap_or(0.0) > 0.0,
            || format!("{stage}: zero duration"),
        )?;
        need(
            records.iter().any(|record| {
                record.path("kind") == row.path("kind")
                    && record.path("submit_id") == row.path("submit_id")
                    && record.path("args") == row.path("args")
            }),
            || format!("{stage}: no matching evidence record"),
        )?;
    }

    submit_checks(&data, events)?;
    overhead_checks(directory, &data, events)?;

    memory_checks(directory, &data)
}

/// Outlier magnitudes, dependency wait fields and the allocation-pressure submit.
fn submit_checks(data: &Value, events: &[Value]) -> io::Result<()> {
    let nanos = |stage: &str| {
        data.path(&format!("gpu_job_outliers.{stage}.duration_ns"))
            .as_f64()
    };
    need(nanos("gpu-job-submit-delay") >= Some(2_000_000.0), || {
        "submit delay under 2 ms".into()
    })?;
    need(
        nanos("gpu-job-test-dependency") >= Some(2_000_000.0),
        || "dependency wait under 2 ms".into(),
    )?;
    let wait = "gpu_job_outliers.gpu-job-test-dependency.args";
    need(
        data.path(&format!("{wait}.stage_mask")).as_f64() == Some(1.0),
        || "dependency stage mask is not 1".into(),
    )?;
    need(
        data.path(&format!("{wait}.signal_lower_bound_ns"))
            .as_i128()
            .zip(
                data.path(&format!("{wait}.signal_upper_bound_ns"))
                    .as_i128(),
            )
            .is_some_and(|(lo, hi)| lo >= 0 && lo <= hi),
        || "dependency signal bounds are inverted".into(),
    )?;
    let pressure: Vec<&Value> = named_in(events, "gpu-job-allocation").collect();
    need(pressure.len() == 1, || {
        format!("{} allocation events, expected 1", pressure.len())
    })?;
    let submit = pressure[0].path("args.arg0").as_i128();
    need(submit.is_some(), || "missing allocation submit".into())?;
    let kind_of_submit = named_in(events, "gpu-job-submit")
        .find(|event| event.path("args.arg0").as_i128() == submit)
        .and_then(|event| event.path("args.arg2").as_f64());
    need(
        kind_of_submit == Some(2.0)
            && pressure[0].path("args.arg1").as_f64() >= Some(f64::from(16 << 20)),
        || "allocation pressure is not a 16 MiB event on a kind-2 submit".into(),
    )?;
    let submits: std::collections::BTreeSet<i128> = named_in(events, "gpu-job-submit")
        .filter_map(|event| event.path("args.arg0").as_i128())
        .collect();
    let affected: std::collections::BTreeSet<i128> = [
        "gpu-job-submit-delay",
        "gpu-job-test-dependency",
        "gpu-test-backdrop",
        "gpu-pipeline-create",
    ]
    .iter()
    .filter_map(|stage| {
        data.path(&format!("gpu_job_outliers.{stage}.submit_id"))
            .as_i128()
    })
    .chain(submit)
    .collect();
    need(
        affected.len() == 5 && affected.is_subset(&submits) && submits.len() > affected.len(),
        || format!("outliers must name 5 distinct submits among {submits:?}: {affected:?}"),
    )?;

    Ok(())
}

fn samples(directory: &std::path::Path) -> io::Result<Vec<Value>> {
    let mut rows = Vec::new();
    for name in ["samples.jsonl", "profiler.samples.jsonl"] {
        match fs::read_to_string(directory.join(name)) {
            Ok(body) => {
                for line in body.lines() {
                    rows.push(stilra_json::parse(line.as_bytes())?);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(rows)
}

/// The profiler's own cost and per-surface evidence in a finished capture.
fn overhead_checks(directory: &std::path::Path, _data: &Value, events: &[Value]) -> io::Result<()> {
    let profiler = report(directory, "profiler.json")?;
    let wakeups = report(directory, "wm.wakeups.json")?;
    let text = fs::read_to_string(directory.join("report.md"))?;
    let positive = |json: &Value, path: &str| json.path(path).as_f64().unwrap_or(0.0) > 0.0;
    need(positive(&profiler, "loop_block_ns"), || {
        "no loop block time".into()
    })?;
    need(
        positive(&profiler, "resource_sampler.heavy_ticks")
            && positive(&profiler, "resource_sampler.heavy_cpu_ns")
            && profiler.path("resource_sampler.heavy_ticks").as_f64()
                <= profiler.path("resource_sampler.ticks").as_f64(),
        || "resource sampler heavy ticks are missing or exceed its ticks".into(),
    )?;
    need(
        positive(&wakeups, "profiler.ring_bytes_reserved")
            && positive(&wakeups, "profiler.sampler.ticks"),
        || "the wm profiler ring or sampler reserved nothing".into(),
    )?;
    let pid = wakeups.path("pid").as_f64().unwrap_or(0.0);
    need(
        text.contains("Per process:") && text.contains(&format!("wm ({pid})")),
        || "report.md lacks the per-process section for the wm".into(),
    )?;
    let rows = samples(directory)?;
    let sources: Vec<&Value> = rows
        .iter()
        .flat_map(|row| row.path("processes").items())
        .filter(|process| process.has("source"))
        .collect();
    need(
        !sources.is_empty()
            && sources
                .iter()
                .all(|row| row.path("tick_cpu_ns").as_f64().is_some()),
        || "sampler rows with a tick cost are missing".into(),
    )?;
    let block = named_in(events, "dump-block").next();
    need(
        block.is_some_and(|event| event.path("dur").as_f64().unwrap_or(0.0) > 0.0),
        || "dump-block span missing from its own capture".into(),
    )?;

    if named_in(events, "surface-lazy-gate").next().is_some() {
        need(text.contains("## Why not lazy"), || {
            "lazy gates traced without the Why not lazy section".into()
        })?;
    }

    Ok(())
}

/// Where the wm's memory sits: classes, a bounded unowned part, heap call sites.
fn memory_checks(directory: &std::path::Path, data: &Value) -> io::Result<()> {
    let text = fs::read_to_string(directory.join("report.md"))?;
    let budget = "memory.idle_budget";
    let at = |path: &str| data.path(&format!("{budget}.{path}")).as_f64();
    need(
        at("wm_pss_kib").unwrap_or(0.0) > 0.0 && data.path(&format!("{budget}.groups")).truthy(),
        || "memory.snapshot.json carries no kernel classes".into(),
    )?;
    need(
        !data
            .path(&format!("{budget}.groups.Heap (brk + glibc arenas)"))
            .is_null(),
        || "no heap group in the memory budget".into(),
    )?;
    need(
        at("unclassified_fraction")
            .is_some_and(|fraction| Some(fraction) < at("unclassified_limit")),
        || "unclassified memory exceeds its limit".into(),
    )?;
    need(at("allocator.live_kib").unwrap_or(0.0) > 0.0, || {
        "no live allocator bytes".into()
    })?;
    need(
        at("pixels.kernel_pss_kib").unwrap_or(0.0) > 0.0
            && data.path(&format!("{budget}.pixels.within_limit")) == &Value::Bool(true),
        || "pixel memory is missing or beyond its limit".into(),
    )?;
    let top = data.path(&format!("{budget}.heap.top")).items();
    need(
        at("heap.live_samples").unwrap_or(0.0) > 0.0 && !top.is_empty(),
        || "no heap samples".into(),
    )?;
    need(
        top.iter()
            .any(|row| row.path("function").as_str() != Some("?"))
            && top
                .iter()
                .all(|row| row.path("live_bytes").as_f64().unwrap_or(0.0) > 0.0),
        || format!("no heap call site resolved to a function: {top:?}"),
    )?;
    need(text.contains("## Idle budget: memory"), || {
        "report.md lacks the memory budget".into()
    })?;
    let resolved = data
        .path("memory.component_heaps")
        .items()
        .iter()
        .any(|row| {
            row.path("component")
                .as_str()
                .is_some_and(|name| name.starts_with("panel"))
                && row.path("top").items().iter().any(|site| {
                    site.path("location")
                        .as_str()
                        .is_some_and(|place| !place.is_empty() && place != "?")
                })
        });
    need(resolved, || {
        "no panel heap call site resolved to file:line".into()
    })?;

    need(text.contains("## Component heap by call site"), || {
        "report.md lacks the component heap section".into()
    })
}

#[cfg(test)]
mod tests;
