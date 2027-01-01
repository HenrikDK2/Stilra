//! Test audit (`WM_TEST_IMAGE_AUDIT=<file>`): after each scanout frame every swapchain
//! image must equal the image just rendered everywhere outside its own stale damage.
//! One line per frame is appended: `ok <seq>` or `bad <seq> image <i> px <n> bbox x,y,w,h`.
use crate::gpu_targets::GpuTargetState;
use std::io::Write;
use stilra_sys_vulkan_canvas::Canvas;
use wm_core_api::layout::Rect;
use wm_state::State;

fn words(bytes: Vec<u8>, mask: u32) -> Vec<u32> {
    let words = bytes.as_chunks::<4>().0.iter();

    words.map(|word| u32::from_le_bytes(*word) & mask).collect()
}

fn covered(rects: &[Rect], x: i32, y: i32) -> bool {
    rects
        .iter()
        .any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
}

/// Gpu audit behaviour of the compositor.
trait GpuAuditOwnState {
    fn dump_image(&self, canvas: &mut Canvas, index: usize) -> Option<Vec<u32>>;
    /// Mismatch lines of image `index` against `reference`, outside its stale `rects`.
    fn audit_image(
        &self,
        canvas: &mut Canvas,
        index: usize,
        reference: &[u32],
        rects: &[Rect],
    ) -> String;
}

impl GpuAuditOwnState for State {
    fn dump_image(&self, canvas: &mut Canvas, index: usize) -> Option<Vec<u32>> {
        canvas.select(index);

        if self.render.output_color.is_some() {
            let bytes = canvas.dump_chain_codes(index).ok().flatten();

            bytes.map(|bytes| words(bytes, 0x3fff_ffff))
        } else {
            canvas.dump().ok().map(|bytes| words(bytes, 0x00ff_ffff))
        }
    }

    fn audit_image(
        &self,
        canvas: &mut Canvas,
        index: usize,
        reference: &[u32],
        rects: &[Rect],
    ) -> String {
        let Some(image) = self.dump_image(canvas, index) else {
            return String::new();
        };

        let width = self.w as usize;
        let mut bad = 0u64;
        let mut bounds: Option<Rect> = None;

        for (at, (a, b)) in reference.iter().zip(&image).enumerate() {
            let (x, y) = ((at % width) as i32, (at / width) as i32);

            if a != b && !covered(rects, x, y) {
                bad += 1;
                let pixel = Rect::new(x, y, 1, 1);
                bounds = Some(bounds.map_or(pixel, |known| known.union(pixel)));
            }
        }

        bounds.map_or_else(String::new, |b| {
            let seq = self.clock.seq;

            format!(
                "bad {seq} image {index} px {bad} bbox {},{},{},{}\n",
                b.x, b.y, b.w, b.h
            )
        })
    }
}

/// Gpu audit behaviour of the compositor.
pub trait GpuAuditState {
    fn audit_images(&mut self, canvas: &mut Canvas);
}

impl GpuAuditState for State {
    fn audit_images(&mut self, canvas: &mut Canvas) {
        let Some(path) = stilra_sys::test_var!("WM_TEST_IMAGE_AUDIT") else {
            return;
        };

        let Some((frame, stale)) = self.gpu_audit_view() else {
            return;
        };

        let Some(reference) = self.dump_image(canvas, frame) else {
            return;
        };

        let mut report = String::new();

        for (index, rects) in stale.iter().enumerate().filter(|(i, _)| *i != frame) {
            report += &self.audit_image(canvas, index, &reference, rects);
        }

        canvas.select(frame);

        if report.is_empty() {
            report = format!("ok {}\n", self.clock.seq);
        }

        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);

        if let Err(error) = file.and_then(|mut file| file.write_all(report.as_bytes())) {
            stilra_log::warn!("app", "audit report: {error}");
        }
    }
}
