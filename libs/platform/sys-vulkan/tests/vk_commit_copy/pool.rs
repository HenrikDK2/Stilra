//! A small commit must not turn a large generic free buffer into a surface spare.
use super::*;

fn abandon_large_commits(canvas: &mut Canvas) -> usize {
    let large = Area {
        width: 1024,
        height: 1024,
        ..full()
    };
    let larger = Area {
        height: 2048,
        ..large
    };
    // The superseding copy becomes the surface's spare. The earlier, smaller
    // allocation enters the generic free list when the surface is released.
    canvas.commit_reserve(ID + 1, large).unwrap().fill(11);
    canvas.commit_reserve(ID + 1, larger).unwrap().fill(22);
    canvas.commit_release(ID + 1);
    let memory = canvas.memory().commit_capacities;
    assert_eq!(memory[0], 0);
    assert_eq!(memory[1], 0);
    assert_eq!(memory[3], 0);
    memory[2]
}

#[test]
fn small_commits_do_not_inherit_oversized_free_buffers() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    submit(&mut canvas, false);
    let initial = abandon_large_commits(&mut canvas);
    let mut hits = 0;
    let mut misses = 0;
    let mut first_pending = 0;
    let mut settled = 0;
    for frame in 0..12 {
        let color = 31 + frame;
        canvas.commit_reserve(ID, full()).unwrap().fill(color);
        let stats = canvas.commit_stats_take(ID);
        hits += stats.pool_hits;
        misses += stats.pool_misses;
        if frame == 0 {
            first_pending = canvas.memory().commit_capacities[0];
        }
        let mut pixels = base_pixels();
        canvas.read_texture(ID, &mut pixels).unwrap();
        assert!(pixels.iter().all(|&byte| byte == color), "pending readback");
        submit(&mut canvas, true);
        canvas.read_texture(ID, &mut pixels).unwrap();
        assert!(
            pixels.iter().all(|&byte| byte == color),
            "uploaded readback"
        );
        canvas.trim_idle_uploads(0).unwrap();
        settled = canvas.memory().commit_capacities.iter().sum();
    }
    eprintln!(
        "commit shrink: free={initial}, first_pending={first_pending}, settled={settled}, hits={hits}, misses={misses}"
    );
    assert_eq!(initial, 4 << 20);
    assert_eq!(first_pending, 64 << 10);
    assert_eq!(settled, 64 << 10);
    assert_eq!(
        (hits, misses),
        (11, 1),
        "reuse after the first small allocation"
    );
}

#[test]
fn detached_commits_report_the_original_pool_lookup() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    submit(&mut canvas, false);
    let mut pixels = base_pixels();
    for (color, expected) in [(31, (0, 1)), (42, (1, 0))] {
        let mut rows = canvas.commit_detach(ID, pixels.len()).unwrap();
        rows.target().unwrap().bytes().fill(color);
        assert!(canvas.commit_attach(ID, full(), rows).is_ok());
        let stats = canvas.commit_stats_take(ID);
        assert_eq!((stats.pool_hits, stats.pool_misses), expected);
        assert_eq!(stats.bytes, pixels.len() as u64);
        assert_eq!(stats.rects, 1);
        submit(&mut canvas, true);
        canvas.reap_completed().unwrap();
        canvas.read_texture(ID, &mut pixels).unwrap();
        assert!(pixels.iter().all(|&byte| byte == color));
    }
}
