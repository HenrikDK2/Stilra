//! A small commit must not turn a large generic free buffer into a surface spare.
use super::*;

fn abandon_large_commits(canvas: &mut Canvas) -> usize {
    let mut uploads = canvas.uploads().unwrap();
    uploads.texture(ID + 1, 1024, 2048, true).unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();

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

#[test]
fn commit_reserve_rejects_unknown_textures_and_oob_rects() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    submit(&mut canvas, false);

    let err = canvas.commit_reserve(ID + 99, full()).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert!(!canvas.commit_pending(ID + 99));

    let bad_rects = [
        Area {
            x: -1,
            y: 0,
            width: 4,
            height: 4,
        },
        Area {
            x: 0,
            y: -1,
            width: 4,
            height: 4,
        },
        Area {
            x: 0,
            y: 0,
            width: 0,
            height: 4,
        },
        Area {
            x: 0,
            y: 0,
            width: 4,
            height: 0,
        },
        Area {
            x: 1,
            y: 0,
            width: WIDTH,
            height: 4,
        },
        Area {
            x: 0,
            y: 1,
            width: 4,
            height: HEIGHT,
        },
        Area {
            x: i32::MAX,
            y: 0,
            width: 1,
            height: 1,
        },
        Area {
            x: 0,
            y: 0,
            width: u32::MAX,
            height: u32::MAX,
        },
    ];
    for rect in bad_rects {
        let err = canvas.commit_reserve(ID, rect).unwrap_err();
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::InvalidInput,
            "rect=({}, {}, {}x{})",
            rect.x,
            rect.y,
            rect.width,
            rect.height
        );
    }
    assert!(!canvas.commit_pending(ID));
}

#[test]
fn commit_attach_rejects_unknown_textures_and_oob_rects() {
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    submit(&mut canvas, false);

    let mut rows = canvas.commit_detach(ID, 4 * 4 * 4).unwrap();
    rows.target().unwrap().bytes().fill(7);
    let rows = canvas
        .commit_attach(
            ID + 99,
            Area {
                x: 0,
                y: 0,
                width: 4,
                height: 4,
            },
            rows,
        )
        .expect_err("unknown texture must be rejected");
    let rows = canvas
        .commit_attach(
            ID,
            Area {
                x: WIDTH as i32 - 2,
                y: 0,
                width: 4,
                height: 4,
            },
            rows,
        )
        .expect_err("OOB rect must be rejected");
    let rows = canvas
        .commit_attach(
            ID,
            Area {
                x: -1,
                y: 0,
                width: 4,
                height: 4,
            },
            rows,
        )
        .expect_err("negative rect must be rejected");
    assert!(!canvas.commit_pending(ID));

    assert!(
        canvas
            .commit_attach(
                ID,
                Area {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 4
                },
                rows
            )
            .is_ok()
    );
    assert!(canvas.commit_pending(ID));
}

#[test]
fn detached_updates_require_the_current_downscale_source_size() {
    use stilra_sys_vulkan::vk::{Downscale, DownscaleSource};
    let Some(mut canvas) = canvas() else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    let physical = (WIDTH / 2, HEIGHT / 2);
    let mut uploads = canvas.uploads().unwrap();
    uploads
        .downscale_target(ID, (WIDTH, HEIGHT), physical)
        .unwrap();
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    let resized = Downscale {
        buffer: (WIDTH + 2, HEIGHT),
        physical,
        alpha: true,
        window: None,
    };
    assert_eq!(
        canvas.downscale_source(ID, &resized),
        DownscaleSource::Missing
    );
    assert_eq!(canvas.downscale_buffer(ID, physical), Some((WIDTH, HEIGHT)));
    assert!(!canvas.texture_matches(ID, physical.0, physical.1, true, false));
    let mut rows = canvas.commit_detach(ID, base_pixels().len()).unwrap();
    rows.target().unwrap().bytes().fill(54);
    assert!(canvas.commit_attach(ID, full(), rows).is_ok());

    // A replacement with the same physical size cannot inherit native damage.
    let mut uploads = canvas.uploads().unwrap();
    assert!(uploads.texture(ID, physical.0, physical.1, true).unwrap());
    assert!(uploads.apply_commits(ID).is_err());
    drop(uploads.paint().unwrap().submit().unwrap());
    canvas.completed().unwrap();
    assert!(canvas.downscale_buffer(ID, physical).is_none());
    let mut pixels = vec![0; (physical.0 * physical.1 * 4) as usize];
    assert!(canvas.read_texture(ID, &mut pixels).is_err());
    canvas.commit_discard(ID);
}
