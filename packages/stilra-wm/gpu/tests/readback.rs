//! Widely separated dirty rects should cost their pixels, even on a large output.
use stilra_sys_vulkan::vk::CapturePlanes;
use wm_core_api::{layout::Rect, pixels::PixelStorage};
use wm_gpu::{Selection, area, capture::CaptureTargets};

#[test]
fn distant_damage_reads_only_changed_pixels_and_preserves_every_gap() {
    let size = (128, 96);
    let Ok(mut renderer) =
        Selection::Software.open::<stilra_sys_vulkan::vk::Canvas>("headless", size)
    else {
        eprintln!("skipped: no Vulkan device");
        return;
    };
    renderer.direct = false;
    let bounds = Rect::new(0, 0, size.0, size.1);
    let mut frame = PixelStorage::default();
    let mut hdr_bytes = Vec::new();
    let sparse = [Rect::new(0, 1, 3, 5), Rect::new(119, 89, 9, 7)];
    let overlap = [Rect::new(1, 2, 10, 4), Rect::new(4, 1, 8, 8)];
    let bands: [Rect; 64] =
        std::array::from_fn(|i| Rect::new((i % 2) as i32 * 96, (i / 2) as i32, 8, 1));
    for (index, rects) in [[bounds].as_slice(), &sparse, &overlap, &bands]
        .into_iter()
        .enumerate()
    {
        renderer
            .capture
            .record(Some(rects.iter().copied()), bounds, false, Some(1));
        let mut uploads = renderer.canvas.uploads().unwrap();
        renderer
            .capture
            .prepare(&mut uploads, CapturePlanes::Scene)
            .unwrap();
        let mut paint = uploads.paint().unwrap();
        for (i, &rect) in rects.iter().enumerate() {
            paint
                .overwrite(area(rect), [(i % 2) as f32, index as f32 / 3., 0.25, 1.])
                .unwrap();
        }
        let fence = paint.submit().unwrap();
        renderer.canvas.completed().unwrap();
        drop(fence);
        renderer
            .finish_capture(CaptureTargets {
                reads_frame: true,
                size,
                drawn: size,
                frame: &mut frame,
                hdr_bytes: &mut hdr_bytes,
                stream: None,
            })
            .unwrap();
        assert_eq!(renderer.capture.completed_epoch(), Some(1));
        assert_eq!(&*frame, renderer.canvas.dump().unwrap());
        if index == 3 {
            let regions: Vec<_> = renderer.canvas.captured_output().unwrap().collect();
            assert_eq!(regions.len(), 2);
            assert!(regions.iter().all(|(_, bytes)| bytes.len() == 4 * 8 * 32));
        }
        if index == 1 {
            let mut copied = 0;
            for (_, bytes) in renderer.canvas.captured_output().unwrap() {
                copied += bytes.len();
            }
            assert_eq!(copied, 4 * (3 * 5 + 9 * 7));
        }
    }
}
