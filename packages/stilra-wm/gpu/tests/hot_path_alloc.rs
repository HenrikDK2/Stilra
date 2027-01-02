//! Isolated process proving the damage a dumb-buffer repaint takes from the mirror
//! costs no allocation per frame once warm.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use stilra_sys_vulkan_api::vk::{Area, CapturePlanes, CaptureUploads};
use wm_core_api::{damage::Damage, layout::Rect};
use wm_gpu::dumb::{Mirroring, mirror_damage};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// Reads back exactly the regions asked for, from storage kept across frames.
#[derive(Default)]
struct Readback(Vec<Area>);

impl CaptureUploads for Readback {
    fn has_capture_storage(&self) -> bool {
        false
    }

    fn capture_copy_count(&self) -> usize {
        0
    }

    fn capture_output(
        &mut self,
        _: CapturePlanes,
        _: Option<Area>,
        _: impl Iterator<Item = Area>,
    ) -> std::io::Result<Option<Area>> {
        Ok(None)
    }

    fn mirror_output(
        &mut self,
        _: bool,
        regions: impl Iterator<Item = Area>,
    ) -> std::io::Result<&[Area]> {
        self.0.clear();
        self.0.extend(regions);
        Ok(&self.0)
    }
}

#[test]
fn warm_dumb_damage_does_not_allocate() {
    let bounds = Rect::new(0, 0, 1920, 1080);
    let dirty = [Rect::new(10, 10, 200, 100), Rect::new(900, 500, 64, 64)];
    let mut mirror = Mirroring::default();
    let mut readback = Readback::default();
    let mut buffers = [Damage::new(1920, 1080), Damage::new(1920, 1080)];

    // The steps of `paint_dumb` around the composition itself.
    let mut frame = || {
        mirror.requested = true;
        let read = mirror_damage(&mut mirror, dirty.into_iter(), bounds, &mut readback);
        assert!(read.is_ok());

        let damage = std::mem::take(&mut mirror.damage);
        assert_eq!(damage.len(), dirty.len());

        for &rect in &damage {
            for buffer in &mut buffers {
                buffer.add(rect);
            }
        }

        mirror.recycle(damage);
        buffers.iter_mut().for_each(Damage::clear);
    };

    frame();

    let before = allocation_totals();
    count_allocations(true);
    (0..100).for_each(|_| frame());
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
