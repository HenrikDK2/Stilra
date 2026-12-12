use super::{Export, Merged};
use crate::obj;
use std::collections::HashSet;

#[test]
fn distinguishes_draws_from_visits_and_preserves_legacy_unknowns() {
    let kinds = HashSet::new();
    let exporter = Export {
        name: "wm.trace.json".into(),
        analyzer_kinds: &kinds,
    };
    let mut merged = Merged::default();
    for (pixels, flags, shader) in [(0, 0, 0), (0, 0, 1), (64, 3, 2), (64, 1, 2)] {
        exporter.bucket(
            &mut merged,
            obj! {
                "name" => "surface-scene", "ph" => "X", "dur" => 1,
                "args" => obj! {"arg0" => 1, "arg1" => pixels, "arg2" => flags, "arg3" => shader}
            },
        );
    }
    let report = merged.work.summary();
    let rows = report["scene"].items();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().map(|r| r["total"].i()).sum::<i64>(), 128);
    assert!(rows.iter().any(|r| r["path"].s() == "BLIT declared opaque"));
    assert!(rows.iter().any(|r| r["path"].s() == "BLIT unknown alpha"));
    assert!(report["capture"].is_null());
}
