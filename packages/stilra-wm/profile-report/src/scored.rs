//! Every key the gauge writers emit has a score area (or is listed as info), so a gauge added
//! here cannot ship unscored: add it to `libs/support/score/src/table.rs`.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use crate::frames::gauges::Gauges;
use crate::gauges::{clients, cpu_sampler, scanout, shm_routes, vram};

fn check(family: &str, parts: &[Vec<u8>], expect: &[&str]) {
    let joined: Vec<_> = parts.iter().map(|p| String::from_utf8_lossy(p)).collect();
    let text = format!("{{{}}}", joined.join(","));
    let keys = stilra_score::leaf_paths(family, &text);

    for want in expect {
        assert!(
            keys.iter().any(|key| key.ends_with(want)),
            "{want} not written in {text}"
        );
    }
    assert_eq!(
        stilra_score::unscored(keys.iter().map(String::as_str)),
        Vec::<&str>::new(),
        "gauge keys with no score area"
    );
}

#[test]
fn profiler_gauges_have_areas() {
    let mut gauges = Vec::new();
    // `write` starts with a comma: it continues an object.
    Gauges::default().write(&mut gauges).unwrap();
    let gauges = gauges[1..].to_vec();
    let mut vram_part = Vec::new();
    let phase = vram::Phase {
        name: "idle".into(),
        peak_bytes: Some(1),
        end_bytes: Some(1),
        samples: 1,
    };
    vram::write(&mut vram_part, &[(1, 2)], &[phase]).unwrap();
    let mut scan = Vec::new();
    scanout::write(&mut scan, scanout::Counts::default()).unwrap();
    let mut shm = Vec::new();
    let route = shm_routes::Key {
        step: "map",
        errno: 1,
        width: 1,
        height: 1,
        bytes: 4,
        format: "x",
        driver: "d".into(),
    };
    shm_routes::write(&mut shm, &[(route, 1)]).unwrap();
    let mut sampler = Vec::new();
    cpu_sampler::write(&mut sampler, None).unwrap();
    check(
        "profiler",
        &[gauges, vram_part, scan, shm, sampler],
        &[
            "vram.phases.peak_bytes",
            "scanout.images",
            "shm_routes.count",
            "cpu_sampler.lost_samples",
            "gauges.time_to_interactive.launcher-open.p50_ns",
            "gauges.session_transitions.vt-switch.p50_ns",
        ],
    );
}

#[test]
fn memory_snapshot_client_peaks_have_areas() {
    let peak = clients::Peak {
        client: "firefox".into(),
        peak_bytes: 9,
        surfaces: 1,
    };
    let mut out = Vec::new();
    clients::write(&mut out, &[peak]).unwrap();
    check("snapshot", &[out], &["client_peaks.peak_bytes"]);
}
