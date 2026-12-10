//! Frames for display hardware that cannot scan out the renderer's images (lavapipe on
//! a real card, a plane that refuses every exported format): Vulkan composes into its
//! own image, the frame's damage is read back into a persistent mirror
//! (`Uploads::mirror_output`), and the CPU copies each buffer's damage from the mirror
//! into the KMS dumb buffer. Only the copy runs on the CPU; nothing composes there.
use super::{Renderer, lost, scene};
use crate::state::State;
use std::io::Result;
use stilra_sys::vk::Uploads;
use wm_core::layout::Rect;

/// A CPU-mapped scanout buffer: `bytes` rows of `pitch` bytes, XRGB8888 words, or
/// XRGB2101010 when `ten_bit`.
pub(crate) struct DumbTarget<'a> {
    pub bytes: &'a mut [u8],
    pub pitch: usize,
    pub ten_bit: bool,
}

/// Readback state of the renderer's frames.
#[derive(Default)]
pub(super) struct Mirroring {
    /// The next frame reads its damage back into the mirror.
    pub(super) requested: bool,
    /// The mirror holds the output's codes (HDR), not BGRA8.
    codes: bool,
    width: usize,
    /// Regions the last mirrored frame read back.
    pub(super) damage: Vec<Rect>,
}

/// Reads this frame's damage back into the mirror when a dumb buffer shows it.
pub(super) fn mirror_damage(
    mirror: &mut Mirroring,
    state: &State,
    uploads: &mut Uploads<'_>,
) -> Result<()> {
    if !std::mem::take(&mut mirror.requested) {
        return Ok(());
    }

    let damage = state.dirty.iter().map(|r| r.clip(state.bounds()));
    let damage = damage.filter(|r| scene::visible(*r)).map(scene::area);
    let regions = uploads.mirror_output(mirror.codes, damage)?;
    mirror.damage.clear();
    let rects = regions
        .iter()
        .map(|a| Rect::new(a.x, a.y, a.width as i32, a.height as i32));
    mirror.damage.extend(rects);

    Ok(())
}

impl State {
    /// Composes this frame on Vulkan with its displayed image mirrored, and waits for
    /// it: a dumb buffer takes no fence. `cursor` draws the pointer in the frame (a
    /// sprite the plane cannot take). Returns the damage the frame read back. A lost
    /// renderer is rebuilt on lavapipe (`State::gpu_fallback`) and the frame composed
    /// there; `None` only without a renderer (the CPU path draws then).
    pub(crate) fn gpu_compose_dumb(&mut self, cursor: bool) -> Option<Vec<Rect>> {
        let mut gpu = self.gpu.take()?;
        gpu.imports.begin_compose(&mut self.trace);

        if gpu.imports.lost {
            self.gpu_lost(gpu, lost::import_error(), &self.dma_poll.clone());
            return self.gpu_compose_dumb(cursor);
        }

        if gpu.software {
            self.dirty.add(self.bounds());
            self.software_backdrops(false);
            gpu.software = false;
        }

        self.cancel_gpu_frame();
        gpu.cursor.sync(self, cursor);
        super::display::damage(self);
        crate::render::hdr_surface::plan(self);
        gpu.propagation.apply(self, &mut gpu.caches);
        gpu.merge_dirty(self);
        gpu.request_mirror(self);

        let frame = gpu.draw(self).and_then(|(fence, _)| {
            gpu.canvas.completed()?;
            gpu.capture.hold(fence, &self.dma_poll)
        });

        if let Err(cause) = frame {
            self.gpu_lost(gpu, cause, &self.dma_poll.clone());
            return self.gpu_compose_dumb(cursor);
        }

        self.dirty.clear();
        let damage = std::mem::take(&mut gpu.mirror.damage);
        self.gpu = Some(gpu);

        Some(damage)
    }
}

impl Renderer {
    /// The next frame reads its damage back into the mirror.
    pub(super) fn request_mirror(&mut self, state: &State) {
        self.mirror.requested = true;
        self.mirror.codes = state.output_color.is_some();
        self.mirror.width = state.w as usize;
    }

    /// Copies `damage` of the mirrored frame into `target`; returns the pixels copied.
    /// Call after `gpu_compose_dumb` (or a mirrored frame's fence).
    pub(crate) fn copy_mirror(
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

/// Headless frames present through emulated dumb buffers (testing only).
pub(super) fn emulating() -> bool {
    #[cfg(feature = "testing")]
    return crate::testing::emulated::active();

    #[cfg(not(feature = "testing"))]
    false
}

impl State {
    /// After a mirrored headless frame's fence, copies it into the emulated buffers.
    pub(super) fn present_emulated(&mut self) -> Result<()> {
        #[cfg(feature = "testing")]
        if let Some(gpu) = self.gpu.as_mut()
            && emulating()
        {
            let damage = std::mem::take(&mut gpu.mirror.damage);

            if !damage.is_empty() {
                let gpu = &*gpu;
                crate::testing::emulated::BUFFERS.with_borrow_mut(|buffers| match buffers {
                    Some(buffers) => buffers.present(gpu, &damage),
                    None => Ok(()),
                })?;
            }
        }

        Ok(())
    }
}
