//! A known scene yields known simulated GPU work counts, the same on every run.
use stilra_sys_vulkan::vk::sim_counters::{self, Frame};
use wm_core_api::layout::Rect;
use wm_gpu::{Selection, area};

fn scene(renderer: &mut wm_gpu::Renderer<stilra_sys_vulkan::vk::Canvas>) -> Frame {
    sim_counters::take();
    let uploads = renderer.canvas.uploads().unwrap();
    let mut paint = uploads.paint().unwrap();
    paint
        .fill(area(Rect::new(0, 0, 64, 32)), [0., 0., 0., 1.])
        .unwrap();
    paint
        .fill(area(Rect::new(10, 10, 16, 8)), [1., 0., 0., 0.5])
        .unwrap();
    let fence = paint.submit().unwrap();
    renderer.canvas.completed().unwrap();
    drop(fence);
    sim_counters::take()
}

#[test]
fn two_fills_count_two_draws_and_their_rect_areas() {
    let Ok(mut renderer) =
        Selection::Software.open::<stilra_sys_vulkan::vk::Canvas>("headless", (128, 96))
    else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    renderer.direct = false;
    scene(&mut renderer);

    let first = scene(&mut renderer);
    let second = scene(&mut renderer);

    assert_eq!(first.passes, 1);
    assert_eq!(first.draws, 2);
    assert_eq!(first.pipeline_binds, 2);
    assert_eq!(first.shaded_px, 64 * 32 + 16 * 8);
    assert_eq!((first.upload_bytes, first.copy_bytes), (0, 0));
    assert!(first.render_cpu_ns > 0);
    assert_eq!(
        Frame {
            render_cpu_ns: 0,
            ..first
        },
        Frame {
            render_cpu_ns: 0,
            ..second
        }
    );
}
