//! Report checks of the `profile-gpu` case.

use crate::minijson::Json;
use crate::profperf::{fail, need, report};
use std::fs;
use std::io;

pub(crate) fn named_in<'a>(events: &'a [Json], name: &'a str) -> impl Iterator<Item = &'a Json> {
    events
        .iter()
        .filter(move |event| event.text("name") == Some(name))
}

pub(crate) fn gpu_checks(directory: &std::path::Path) -> io::Result<()> {
    let data = report(directory, "report.json")?;
    let evidence = report(directory, "gpu.evidence.json")?;
    let trace = report(directory, "wm.trace.json")?;
    let events = trace.items("traceEvents");
    need(data.num("session.outputs.0.scale") == Some(1.15), || {
        "the GPU case runs on a 1.15 scale output".into()
    })?;
    need(
        data.items("evidence.accepted")
            .iter()
            .any(|row| row.text("file") == Some("gpu.evidence.json")),
        || "gpu.evidence.json is not in the accepted evidence index".into(),
    )?;
    need(
        evidence.text("coverage.driver_shader_cache.status") == Some("unavailable"),
        || "driver shader cache coverage should be unavailable".into(),
    )?;
    let has = |kind: &str, signal: Option<&str>| {
        named_in(events, kind)
            .any(|event| signal.is_none_or(|key| !event.is_empty(&format!("args.{key}"))))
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
            evidence.text(&format!("coverage.{capability}.status")) == Some(want),
            || format!("{capability} coverage is not {want}"),
        )?;
    }

    let records = evidence.items("records");
    let pid = data.num("capture.wm_pid");
    let ticks = data.num("capture.process_start_ticks");
    need(ticks.unwrap_or(0.0) > 0.0 && !records.is_empty(), || {
        "no process identity or evidence records".into()
    })?;
    need(
        records
            .iter()
            .all(|row| row.num("pid") == pid && row.num("process_start_ticks") == ticks),
        || "an evidence record belongs to another process".into(),
    )?;

    for stage in [
        "gpu-job-submit-delay",
        "gpu-job-test-dependency",
        "gpu-test-backdrop",
        "gpu-pipeline-create",
    ] {
        let path = format!("gpu_job_outliers.{stage}");
        let row = data
            .path(&path)
            .ok_or_else(|| fail(format!("no outlier row {stage}")))?;
        let site = row.text("args.submit_site").unwrap_or("");
        need(row.num("submit_id").is_some(), || {
            format!("{stage}: no submit id")
        })?;
        need(site.ends_with("hdr::submit (SDR)"), || {
            format!("{stage}: submit site {site:?}")
        })?;
        need(row.num("duration_ns").unwrap_or(0.0) > 0.0, || {
            format!("{stage}: zero duration")
        })?;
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
fn submit_checks(data: &Json, events: &[Json]) -> io::Result<()> {
    let nanos = |stage: &str| data.num(&format!("gpu_job_outliers.{stage}.duration_ns"));
    need(nanos("gpu-job-submit-delay") >= Some(2_000_000.0), || {
        "submit delay under 2 ms".into()
    })?;
    need(
        nanos("gpu-job-test-dependency") >= Some(2_000_000.0),
        || "dependency wait under 2 ms".into(),
    )?;
    let wait = "gpu_job_outliers.gpu-job-test-dependency.args";
    need(data.num(&format!("{wait}.stage_mask")) == Some(1.0), || {
        "dependency stage mask is not 1".into()
    })?;
    need(
        data.num(&format!("{wait}.signal_lower_bound_ns"))
            <= data.num(&format!("{wait}.signal_upper_bound_ns")),
        || "dependency signal bounds are inverted".into(),
    )?;
    let pressure: Vec<&Json> = named_in(events, "gpu-job-allocation").collect();
    need(pressure.len() == 1, || {
        format!("{} allocation events, expected 1", pressure.len())
    })?;
    let submit = pressure[0].num("args.arg0");
    let kind_of_submit = named_in(events, "gpu-job-submit")
        .find(|event| event.num("args.arg0") == submit)
        .and_then(|event| event.num("args.arg2"));
    need(
        kind_of_submit == Some(2.0) && pressure[0].num("args.arg1") >= Some(f64::from(16 << 20)),
        || "allocation pressure is not a 16 MiB event on a kind-2 submit".into(),
    )?;
    let submits: Vec<f64> = named_in(events, "gpu-job-submit")
        .filter_map(|event| event.num("args.arg0"))
        .collect();
    let mut affected: Vec<f64> = [
        "gpu-job-submit-delay",
        "gpu-job-test-dependency",
        "gpu-test-backdrop",
        "gpu-pipeline-create",
    ]
    .iter()
    .filter_map(|stage| data.num(&format!("gpu_job_outliers.{stage}.submit_id")))
    .chain(submit)
    .collect();
    affected.sort_by(f64::total_cmp);
    affected.dedup();
    need(
        affected.len() == 5 && submits.iter().any(|id| !affected.contains(id)),
        || format!("outliers must name 5 distinct submits among {submits:?}: {affected:?}"),
    )?;

    Ok(())
}

/// The profiler's own cost and per-surface evidence in a finished capture.
fn overhead_checks(directory: &std::path::Path, _data: &Json, events: &[Json]) -> io::Result<()> {
    let profiler = report(directory, "profiler.json")?;
    let wakeups = report(directory, "wm.wakeups.json")?;
    let text = fs::read_to_string(directory.join("report.md"))?;
    let positive = |json: &Json, path: &str| json.num(path).unwrap_or(0.0) > 0.0;
    need(positive(&profiler, "loop_block_ns"), || {
        "no loop block time".into()
    })?;
    need(
        positive(&profiler, "resource_sampler.heavy_ticks")
            && positive(&profiler, "resource_sampler.heavy_cpu_ns")
            && profiler.num("resource_sampler.heavy_ticks")
                <= profiler.num("resource_sampler.ticks"),
        || "resource sampler heavy ticks are missing or exceed its ticks".into(),
    )?;
    need(
        positive(&wakeups, "profiler.ring_bytes_reserved")
            && positive(&wakeups, "profiler.sampler.ticks"),
        || "the wm profiler ring or sampler reserved nothing".into(),
    )?;
    let pid = wakeups.num("pid").unwrap_or(0.0);
    need(
        text.contains("Per process:") && text.contains(&format!("wm ({pid})")),
        || "report.md lacks the per-process section for the wm".into(),
    )?;
    let rows: Vec<Json> = ["samples.jsonl", "profiler.samples.jsonl"]
        .iter()
        .filter_map(|name| fs::read_to_string(directory.join(name)).ok())
        .flat_map(|body| {
            body.lines()
                .filter_map(crate::minijson::parse)
                .collect::<Vec<_>>()
        })
        .collect();
    let sources: Vec<&Json> = rows
        .iter()
        .flat_map(|row| row.items("processes"))
        .filter(|process| process.path("source").is_some())
        .collect();
    need(
        !sources.is_empty() && sources.iter().all(|row| row.num("tick_cpu_ns").is_some()),
        || "sampler rows with a tick cost are missing".into(),
    )?;
    let block = named_in(events, "dump-block").next();
    need(
        block.is_some_and(|event| event.num("dur").unwrap_or(0.0) > 0.0),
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
fn memory_checks(directory: &std::path::Path, data: &Json) -> io::Result<()> {
    let text = fs::read_to_string(directory.join("report.md"))?;
    let budget = "memory.idle_budget";
    let at = |path: &str| data.num(&format!("{budget}.{path}"));
    need(
        at("wm_pss_kib").unwrap_or(0.0) > 0.0 && !data.is_empty(&format!("{budget}.groups")),
        || "memory.snapshot.json carries no kernel classes".into(),
    )?;
    need(
        data.path(&format!("{budget}.groups.Heap (brk + glibc arenas)"))
            .is_some(),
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
            && data.path(&format!("{budget}.pixels.within_limit")) == Some(&Json::Bool(true)),
        || "pixel memory is missing or beyond its limit".into(),
    )?;
    let top = data.items(&format!("{budget}.heap.top"));
    need(
        at("heap.live_samples").unwrap_or(0.0) > 0.0 && !top.is_empty(),
        || "no heap samples".into(),
    )?;
    need(
        top.iter().any(|row| row.text("function") != Some("?"))
            && top
                .iter()
                .all(|row| row.num("live_bytes").unwrap_or(0.0) > 0.0),
        || format!("no heap call site resolved to a function: {top:?}"),
    )?;
    need(text.contains("## Idle budget: memory"), || {
        "report.md lacks the memory budget".into()
    })?;
    let resolved = data.items("memory.component_heaps").iter().any(|row| {
        row.text("component")
            .is_some_and(|name| name.starts_with("panel"))
            && row.items("top").iter().any(|site| {
                site.text("location")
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
