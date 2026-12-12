use super::{Result, Stage, Stamps, TraceEvent, WARMUP};

/// Matching trace stamps, one per key press within `[first press, end)`.
fn matching<'a>(
    trace: &'a [TraceEvent],
    presses: &[i64],
    end: i64,
    name: &str,
) -> Result<Vec<&'a TraceEvent>> {
    let found: Vec<_> = trace
        .iter()
        .filter(|e| e.name == name && (name != "key_in" || e.arg.ends_with(":1")))
        .filter(|e| presses[0] <= e.stamp && e.stamp < end)
        .collect();
    let limits = presses.iter().skip(1).chain(std::iter::once(&end));
    let aligned = presses
        .iter()
        .zip(limits)
        .zip(&found)
        .all(|((a, b), t)| *a <= t.stamp && t.stamp < *b);

    if found.len() != presses.len() || !aligned {
        return Err(format!("unmatched {name} in key response"));
    }

    Ok(found)
}

pub(super) fn stages(
    trace: &[TraceEvent],
    stamps: &Stamps,
    flips: &[i64],
    end: i64,
) -> Result<Vec<Stage>> {
    let presses = &stamps.presses[WARMUP..];
    let find = |name| matching(trace, presses, end, name);
    let times = |events: &[&TraceEvent]| events.iter().map(|event| event.stamp).collect();
    let dispatch = find("key_in")?;
    let traced = trace.iter().any(|e| e.name == "kms-latch");
    let mut stages: Vec<Stage> = vec![
        ("virtual key", presses.to_vec()),
        ("dispatch", times(&dispatch)),
    ];

    if traced {
        let queued = find("keyboard-queued")?;
        if dispatch
            .iter()
            .zip(&queued)
            .any(|(press, queue)| press.arg.strip_suffix(":1") != Some(queue.arg.as_str()))
        {
            return Err("mismatched keyboard queue event".into());
        }
        stages.push(("queued", times(&queued)));
        stages.push(("flush", times(&find("keyboard-flush")?)));
    }

    stages.push(("received", stamps.receipts[WARMUP..].to_vec()));
    stages.push(("commit", stamps.commits[WARMUP..].to_vec()));

    if traced {
        stages.push(("ready", times(&find("kms-ready")?)));
        stages.push(("latch", times(&find("kms-latch")?)));
    } else {
        stages.push(("frame", times(&find("frame")?)));
    }

    stages.push(("flip", flips.to_vec()));

    Ok(stages)
}
