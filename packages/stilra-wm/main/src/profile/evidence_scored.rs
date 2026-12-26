//! Every gauge key of the real `profiler.json` has a score area (or is listed as info), so a new
//! gauge cannot ship unscored. Add the key to `libs/support/score/src/table.rs`.

use super::evidence;
use wm_profile_report::frames::gauges::Gauges;

#[stilra_unit::test]
fn every_profiler_json_gauge_has_an_area() {
    let mut out = Vec::new();
    evidence::overhead(
        &evidence::capture_gauges(0),
        &[(10, 721), (12, 342)],
        &mut out,
        (0, 0, 0),
        0,
        &Gauges::default(),
    )
    .unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains(r#""peak_bytes":721,"end_bytes":342,"samples":2"#));
    let keys = stilra_score::leaf_paths("profiler", &text);
    assert!(keys.len() > 40, "profiler.json read as {keys:?}");
    for area in ["vram.", "scanout.", "cpu_sampler.", "gauges.frame_pacing."] {
        assert!(
            keys.iter().any(|k| k.contains(area)),
            "{area} missing in {text}"
        );
    }
    let missing = stilra_score::unscored(keys.iter().map(String::as_str));
    assert!(
        missing.is_empty(),
        "gauge keys with no score area: {missing:?}"
    );
}
