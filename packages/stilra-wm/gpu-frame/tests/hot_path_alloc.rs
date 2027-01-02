//! Isolated process proving the per-frame HDR layer checks allocates nothing once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys_vulkan_pipelines::shaders::Color;
use wm_core_api::layout::Rect;
use wm_gpu_frame::hdr_direct::{HdrLayer, blends, covered, encodes_directly, with_scratch};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn warm_hdr_layer_checks_do_not_allocate() {
    let full = Rect::new(0, 0, 1920, 1080);
    let frame = || {
        with_scratch(|scratch| {
            scratch.layers.clear();
            scratch.pq.clear();
            scratch.pq.push(full);
            scratch.layers.push(HdrLayer {
                texture: 1,
                opaque: true,
                above: Rect::default(),
                buffer: full,
                content: full,
                transform: Color {
                    rows: [[0.; 4]; 3],
                    src: [0.; 4],
                    dst: [0.; 4],
                    src_y: [0.; 3],
                    src_tf: 0,
                    dst_y: [0.; 3],
                    dst_tf: 0,
                    tone: [0.; 4],
                },
            });
            assert!(covered(&scratch.layers, full));
            assert!(!blends(&scratch.layers, &scratch.pq));
            assert!(encodes_directly(
                &scratch.layers,
                &scratch.pq,
                &scratch.shown,
                false
            ));
        });
    };

    // The first turn grows the reused buffers.
    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
