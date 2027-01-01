//! Per-frame surface membership for GPU resources. The scene itself is in
//! stacking order, so repeated id lookups there would scan it once per resource.

use super::banner;
use super::color;
use super::cursor;
use super::ghost;
use super::hdr;
use super::overview;
use crate::commit::scaled::downscale::ScaledDownscaleStateOps as _;
use crate::commit::scaled::gpu::ScaledGpuSurfaceOps as _;
use crate::commit::scaled::texture::ScaledTextureSurfaceOps as _;
#[cfg(feature = "unit-tests")]
use crate::state::State;
use crate::state::Surface;
use stilra_sys_vulkan::vk::Canvas;
use wayland_server::Resource;

pub(crate) mod snapshot;
#[cfg(feature = "unit-tests")]
mod tests;

#[derive(Default)]
pub(super) struct Retention {
    /// Mapped surface id and whether its ordinary texture must survive.
    mapped: Vec<(u32, bool)>,
    parked: Option<u32>,
    snapshots: snapshot::Snapshots,
}

impl Retention {
    pub(super) fn prepare(
        &mut self,
        state: &State,
        canvas: &Canvas,
        holds: &super::shm_holds::Holds,
    ) -> Option<usize> {
        self.mapped.clear();
        let mut candidate = None;
        let mut now = None;
        let mut occupied = false;
        for (index, surface) in state.surfaces.iter().enumerate().filter(|(_, s)| s.mapped) {
            let keep = surface.image.solid_pixel.is_none()
                && !dma_replaces_texture(state, canvas, surface)
                && (holds.holds(surface.id)
                    || canvas.commit_pending(surface.id)
                    || keep_texture(state, surface));
            if self.parked == Some(surface.id) {
                occupied = !surface_shown(state, surface);
            } else if self.parked.is_none()
                && !self.snapshots.busy()
                && !keep
                && surface.image.solid_pixel.is_none()
                && surface.native_scaled_image().is_some()
                && !super::lazy::without_texture(surface)
                && state.can_park_downscaled(
                    surface,
                    *now.get_or_insert_with(stilra_sys::time::monotonic_ns),
                )
            {
                candidate = Some(index);
                self.parked = Some(surface.id);
                occupied = true;
            }
            self.mapped.push((surface.id, keep));
        }
        self.mapped.sort_unstable_by_key(|&(id, _)| id);
        if !occupied && self.parked.is_some() {
            self.snapshots.cancel();
            self.parked = None;
        }
        candidate
    }

    pub(super) fn preserve(&mut self, id: u32) {
        self.parked = None;
        if let Ok(index) = self.mapped.binary_search_by_key(&id, |&(key, _)| key) {
            self.mapped[index].1 = true;
        }
    }

    /// Texture residency also covers frame resources that have no surface.
    /// Borrow the prepared membership and scene for this retain call only.
    pub(super) fn for_frame<'a>(&'a self, state: &'a State) -> impl Fn(u32) -> bool + 'a {
        let tuned = state.render.sdr_output.is_some();
        let pq_grid = color::hdr_cube(state).is_some();
        let overview_visible = state.render.anim.overview.visible();
        move |id| {
            (id == color::SDR_LUT && tuned)
                || (id == color::HDR_LUT && pq_grid)
                || (id == overview::CHROME_TEXTURE && overview_visible)
                || self.texture(id) == Some(true)
                || ghost::ghost_shown(state, id)
                || hdr::native_shown(state, id)
                || (id == cursor::TEXTURE && state.pointer.cursor.pass.is_some())
                || (id == banner::TEXTURE && banner::shown(state).is_some())
        }
    }

    /// Damage and native path history survive even if the texture does not.
    pub(super) fn texture(&self, id: u32) -> Option<bool> {
        self.mapped
            .binary_search_by_key(&id, |&(key, _)| key)
            .ok()
            .map(|index| self.mapped[index].1)
    }
}

pub(super) fn surface_shown(state: &State, surface: &Surface) -> bool {
    surface.rect.is_some()
        || surface.visual.is_some()
        || surface.captured
        || state.render.anim.overview.visible()
        || state.overlay_shows(surface.id)
}

/// Whether an active Vulkan-sampled dma-buf makes the ordinary `Texture` slot redundant.
fn dma_replaces_texture(state: &State, canvas: &Canvas, surface: &Surface) -> bool {
    let Some(buffer) = surface.dma.current.as_ref() else {
        return false;
    };
    if surface.scaling.resample
        || !surface.dma.idle()
        || surface.dma.active_copy.is_some()
        || surface.image.upload.lazy
    {
        return false;
    }

    let Some(image) = buffer.data::<wm_buffer::dmabuf::Image>() else {
        return false;
    };
    if image.map.is_some() || image.inverted {
        return false;
    }

    // A GPU-converted HDR dma-buf needs its SDR shadow texture only while shown;
    // on reveal `dmabuf::shadow::draw` regenerates it directly from the dma-buf.
    if surface.image.hdr.as_deref().is_some_and(|hdr| hdr.is_gpu()) {
        return !surface_shown(state, surface);
    }
    if surface.image.hdr.is_some() {
        return false;
    }

    // `Sampling::Gain` samples the dma-buf directly at `surface.id`, replacing any
    // ordinary uploaded texture slot.
    canvas.dmabuf_sampled(surface.id)
}

/// A hidden image can be uploaded on reveal when complete current CPU pixels remain.
fn keep_texture(state: &State, surface: &Surface) -> bool {
    if surface.image.upload.lazy
        || surface.image.upload.lost
        || surface.held.is_some()
        || surface.dma.current.is_some()
        || !surface.dma.idle()
        || surface.dma.active_copy.is_some()
        || surface.image.ten_bit
        || surface.image.hdr.is_some()
        || surface.rect.is_some()
        || surface.visual.is_some()
        || surface.captured
        || state.render.anim.overview.visible()
        || state.overlay_shows(surface.id)
    {
        return true;
    }

    if surface.native_scaled_image().is_some() {
        return !surface.native_pixels_held();
    }

    let (width, height) = (surface.image.w, surface.image.h);
    width <= 0 || height <= 0 || surface.image.pixels.len() != width as usize * height as usize * 4
}

#[cfg(feature = "unit-tests")]
mod dma_tests {
    use super::*;
    use crate::state::PixelStorage;
    use std::os::fd::AsFd;
    use std::rc::Rc;
    use stilra_sys_vulkan::vk::Area;
    use stilra_sys_vulkan::vk::Device;
    use stilra_sys_vulkan::vk::DmabufDraw;
    use stilra_sys_vulkan::vk::Format;
    use stilra_sys_vulkan::vk::QuadPipelines;
    use stilra_sys_vulkan::vk::WriteFence;
    use stilra_sys_vulkan::vk::external::ImageSize;
    use stilra_sys_vulkan::vk::external::Plane;
    use wayland_server::protocol::wl_buffer::WlBuffer;
    use wm_buffer::dmabuf::Image;
    use wm_core::layout::Rect;

    fn dmabuf_buffer(
        display: &wayland_server::Display<State>,
        client: &wayland_server::Client,
        inverted: bool,
    ) -> WlBuffer {
        let mut image = Image::unmapped_for_test();
        image.inverted = inverted;
        client
            .create_resource::<WlBuffer, _, State>(&display.handle(), 1, image)
            .unwrap()
    }

    #[stilra_unit::test]
    fn active_dmabuf_drops_redundant_ordinary_texture_slot() {
        let Ok(device) = Device::open(0) else {
            return eprintln!("skipped: no Vulkan device");
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let Ok(mut producer) = Canvas::new(graphics.clone(), 8, 4) else {
            return;
        };
        if producer.make_scanout(Format::AR24, Some(&[0]), 1).is_err() {
            return eprintln!("skipped: scanout export unavailable");
        }
        let mut paint = producer.begin().unwrap();
        paint
            .overwrite(
                Area {
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 4,
                },
                [0.2, 0.4, 0.6, 1.0],
            )
            .unwrap();
        drop(paint.submit().unwrap());
        producer.reap_completed().unwrap();
        let source = producer.export(0).unwrap();
        let mut canvas = Canvas::new(graphics, 8, 4).unwrap();
        let planes: Vec<_> = source
            .planes
            .iter()
            .map(|&(offset, stride)| Plane {
                fd: source.fd.as_fd(),
                offset: offset.into(),
                stride,
            })
            .collect();
        let Ok(dmabuf_tex) = canvas.import_dmabuf(
            ImageSize {
                width: 8,
                height: 4,
            },
            Format::AR24,
            source.modifier,
            &planes,
            None,
        ) else {
            return eprintln!("skipped: dma-buf import unavailable");
        };

        let (display, mut state, _client) = crate::backend::kms::cursor_state();
        let id = state.surfaces[1].id;
        let client = state.surfaces[1].obj.client().unwrap();

        let surface = &mut state.surfaces[1];
        surface.mapped = true;
        surface.rect = None;
        surface.visual = None;
        surface.image.w = 8;
        surface.image.h = 4;
        surface.image.pixels = PixelStorage::new(8 * 4 * 4);
        surface.dma.current = Some(dmabuf_buffer(&display, &client, false));

        // Before Vulkan samples the dma-buf directly, copier/fallback keeps the texture.
        let holds = super::super::shm_holds::Holds::default();
        let mut retention = Retention::default();
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(true));

        // Once Uploads::dmabuf binds the dma-buf directly at `id`, ordinary texture is redundant.
        {
            let mut uploads = canvas.uploads().unwrap();
            uploads
                .dmabuf(
                    id,
                    &dmabuf_tex,
                    DmabufDraw {
                        alpha: false,
                        signal_gain: 1.0,
                        writes: WriteFence::Implicit,
                        crop: None,
                        linear: false,
                    },
                )
                .unwrap();
            drop(uploads.paint().unwrap().submit().unwrap());
        }
        canvas.reap_completed().unwrap();
        assert!(canvas.dmabuf_sampled(id));

        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(false));

        // Visible surfaces actively sampled via dma-buf also drop redundant ordinary slots.
        state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(false));

        // Inverted dmabufs use the copier path and must keep their ordinary texture.
        state.surfaces[1].dma.current = Some(dmabuf_buffer(&display, &client, true));
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(true));

        // Resampled dmabufs keep their downscale target.
        state.surfaces[1].dma.current = Some(dmabuf_buffer(&display, &client, false));
        state.surfaces[1].scaling.resample = true;
        retention.prepare(&state, &canvas, &holds);
        assert_eq!(retention.texture(id), Some(true));
    }
}
