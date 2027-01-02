//! Frames for display hardware that cannot scan out the renderer's images (lavapipe on
//! a real card, a plane that refuses every exported format): Vulkan composes into its
//! own image, the frame's damage is read back into a persistent mirror
//! (`Uploads::mirror_output`), and the CPU copies each buffer's damage from the mirror
//! into the KMS dumb buffer. Only the copy runs on the CPU; nothing composes there.
use crate::{Renderer, area, visible};
use std::io::Result;
use stilra_sys_vulkan_api::vk::CaptureUploads;
use wm_core_api::layout::Rect;

/// A CPU-mapped scanout buffer: `bytes` rows of `pitch` bytes, XRGB8888 words, or
/// XRGB2101010 when `ten_bit`.
pub struct DumbTarget<'a> {
    pub bytes: &'a mut [u8],
    pub pitch: usize,
    pub ten_bit: bool,
}

/// Readback state of the renderer's frames.
#[derive(Default)]
pub struct Mirroring {
    /// The next frame reads its damage back into the mirror.
    pub requested: bool,
    /// The mirror holds the output's codes (HDR), not BGRA8.
    codes: bool,
    width: usize,
    /// Regions the last mirrored frame read back.
    pub damage: Vec<Rect>,
}

impl Mirroring {
    /// Takes back the list a dumb repaint took from `damage`, so the next frame
    /// fills it without allocating.
    #[inline]
    pub fn recycle(&mut self, mut damage: Vec<Rect>) {
        damage.clear();
        self.damage = damage;
    }
}

/// Reads this frame's damage (`dirty`, clipped to `bounds`) back into the
/// mirror when a dumb buffer shows it.
pub fn mirror_damage(
    mirror: &mut Mirroring,
    dirty: impl Iterator<Item = Rect>,
    bounds: Rect,
    uploads: &mut impl CaptureUploads,
) -> Result<()> {
    if !std::mem::take(&mut mirror.requested) {
        return Ok(());
    }

    let damage = dirty.map(|r| r.clip(bounds));
    let damage = damage.filter(|r| visible(*r)).map(area);
    let regions = uploads.mirror_output(mirror.codes, damage)?;
    stilra_trace::profile::instant!(
        "mirror-plan",
        [
            regions
                .iter()
                .map(|area| 4 * u64::from(area.width) * u64::from(area.height))
                .sum(),
            regions.len() as u64,
            u64::from(mirror.codes),
            0
        ]
    );
    mirror.damage.clear();
    let rects = regions
        .iter()
        .map(|a| Rect::new(a.x, a.y, a.width as i32, a.height as i32));
    mirror.damage.extend(rects);

    Ok(())
}

impl<C: stilra_sys_vulkan_api::vk::RenderCanvas> Renderer<C> {
    /// The next frame reads its damage back into the mirror: output `codes`
    /// (HDR) or BGRA8, rows of `width` pixels.
    pub fn request_mirror(&mut self, codes: bool, width: usize) {
        self.mirror.requested = true;
        self.mirror.codes = codes;
        self.mirror.width = width;
    }

    /// Copies `damage` of the mirrored frame into `target`; returns the pixels copied.
    /// Call after `gpu_compose_dumb` (or a mirrored frame's fence).
    pub fn copy_mirror(
        &self,
        target: &mut DumbTarget<'_>,
        damage: impl Iterator<Item = Rect>,
    ) -> Result<u64> {
        let Some(mirror) = self.canvas.mirror()? else {
            return Ok(0);
        };

        let width = self.mirror.width;
        let mut copied = 0;

        for rect in damage {
            let (x, w) = (rect.x as usize, rect.w as usize);

            for y in rect.y as usize..(rect.y + rect.h) as usize {
                let from = &mirror[(y * width + x) * 4..(y * width + x + w) * 4];
                let to = &mut target.bytes[y * target.pitch + x * 4..][..w * 4];

                if target.ten_bit && !self.mirror.codes {
                    expand_row(from, to);
                } else {
                    to.copy_from_slice(from);
                }
            }

            copied += (w * rect.h as usize) as u64;
        }

        Ok(copied)
    }
}

/// BGRA8 pixels to XRGB2101010 words (an XR30-only plane showing SDR).
fn expand_row(from: &[u8], to: &mut [u8]) {
    let expand = |v: u8| (u32::from(v) << 2) | (u32::from(v) >> 6);

    for (pixel, &[b, g, r, _]) in to
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(from.as_chunks::<4>().0)
    {
        *pixel = (expand(r) << 20 | expand(g) << 10 | expand(b)).to_le_bytes();
    }
}
