use super::{upload, upload_routes};
use stilra_sys_vulkan_api::vk::CommitStats;
use stilra_trace::profile;

#[test]
fn each_upload_reports_its_staged_and_held_writes_once() {
    let staged = CommitStats {
        bytes: 48,
        rects: 3,
        pool_hits: 2,
        pool_misses: 1,
        pinned_bytes: 0,
    };
    let held = CommitStats {
        rects: 1,
        pinned_bytes: 32,
        ..CommitStats::default()
    };
    profile::start();
    for (id, writes) in [
        (1, &[staged][..]),
        (2, &[staged, held][..]),
        (3, &[held][..]),
    ] {
        let mut span = upload(id, false);
        upload_routes(&mut span, id, writes);
    }

    let bounds = wm_core_api::layout::Rect::new(0, 0, 20, 20);
    drop(super::upload_rects(4, &[bounds], bounds));
    let trace = profile::stop();
    let packets = |name| {
        let mut rows: Vec<_> = trace
            .samples()
            .iter()
            .filter(|sample| sample.name == name)
            .map(|sample| sample.args)
            .collect();
        rows.sort_unstable();
        rows
    };
    assert_eq!(packets("surface-full-upload"), [[4, 0, 0, 0]]);
    let pool = (2 << 32) | 1;
    assert_eq!(
        packets("surface-damage-upload"),
        [[1, 48, 3, pool], [2, 80, 4, pool], [3, 32, 1, 0]]
    );
    assert_eq!(
        packets("surface-upload-path"),
        [[1, 48, 0, 0], [2, 48, 32, 0], [3, 0, 32, 0]]
    );
}
