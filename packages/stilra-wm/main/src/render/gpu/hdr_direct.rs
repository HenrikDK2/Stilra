//! Which HDR frames skip the light image (`Paint::light_encoded`): every damaged
//! pixel then has one opaque source, so blending in light is not needed. Also holds
//! reusable per-frame scratch storage for `hdr::submit`.
use super::hdr::shader;
use super::scene::{area, visible};
use crate::effects::Scene;
use crate::render::output_color::OutputColor;
use crate::state::State;
use stilra_sys_vulkan::shaders::Color;
use stilra_sys_vulkan::vk::{Area, Shown};
use wm_core::layout::Rect;

/// One visible output-space HDR surface intersecting this frame's PQ damage.
pub(super) struct HdrLayer {
    pub texture: u32,
    pub opaque: bool,
    pub above: Rect,
    /// Where the native image lies; `content` clips it.
    pub buffer: Rect,
    pub content: Rect,
    pub transform: Color,
}

#[derive(Default)]
pub(super) struct HdrScratch {
    pq_areas: Vec<Rect>,
    pub pq: Vec<Rect>,
    pub shown: Vec<Shown>,
    pub layers: Vec<HdrLayer>,
    sdr_areas: Vec<Rect>,
    pub sdr_damage: Vec<Area>,
    pub sdr_shade: Vec<(Area, [f32; 4])>,
}

thread_local! {
    static HDR_SCRATCH: std::cell::RefCell<HdrScratch> =
        std::cell::RefCell::new(HdrScratch::default());
}

pub(super) fn with_scratch<R>(action: impl FnOnce(&mut HdrScratch) -> R) -> R {
    HDR_SCRATCH.with(|cell| {
        let mut borrowed = cell.try_borrow_mut().ok();
        let mut fallback = borrowed.is_none().then(HdrScratch::default);
        let scratch = borrowed
            .as_deref_mut()
            .unwrap_or_else(|| fallback.as_mut().expect("fallback initialized"));
        action(scratch)
    })
}

impl HdrScratch {
    /// Collects PQ damage rects and builds the visible output-space HDR layer list once.
    pub(super) fn prepare(&mut self, state: &State, scene: &Scene<'_>, output: &OutputColor) {
        self.pq_areas.clear();
        if !state.mixed_hdr() {
            self.pq_areas.push(state.drawn_area());
        } else {
            self.pq_areas.extend(
                state
                    .outputs
                    .iter()
                    .filter(|head| head.hdr)
                    .map(|head| head.canvas),
            );
        }

        self.pq.clear();
        for damage in state.dirty.iter() {
            for &head in &self.pq_areas {
                let clipped = damage.clip(head).clip(scene.bounds);
                if visible(clipped) {
                    self.pq.push(clipped);
                }
            }
        }

        self.layers.clear();
        if self.pq.is_empty() {
            return;
        }

        for surface in scene.ordered() {
            if state.overlay_shows(surface.id) {
                continue;
            }

            if let Some(parts) = state.hdr.foregrounds.get(surface.id) {
                let transform = shader(&output.frame_transform(), false);
                for &content in &parts.shadow {
                    self.layers.push(HdrLayer {
                        texture: surface.id,
                        opaque: false,
                        above: Rect::default(),
                        buffer: surface.buffer_rect(),
                        content,
                        transform,
                    });
                }
                continue;
            }
            let Some(image) = surface.image.hdr.as_deref() else {
                continue;
            };
            let Some(path) = image.output_path().filter(|_| surface.rect.is_some()) else {
                continue;
            };

            let buffer = surface.buffer_rect();
            let content = buffer.clip(surface.content());
            if !self.pq.iter().any(|&damage| visible(content.clip(damage))) {
                continue;
            }

            let (_, _, source) = image.native();
            let opaque = path != "over";
            let mut transform = shader(&output.surface_transform(source, path == "copy"), opaque);
            let buffer = image
                .is_gpu()
                .then(|| {
                    let origin = (buffer.x, buffer.y);
                    super::dmabuf::converted_area(surface, origin, &mut transform)
                })
                .flatten()
                .unwrap_or(buffer);
            // The SDR frame can hold the backdrop or the foreground at
            // each pixel. Where both are needed around translucent HDR,
            // leave that overlap to the SDR composite.
            let above = image.above.get();
            let coverage = image.coverage.borrow();
            let pieces = if opaque || above.is_empty() {
                std::slice::from_ref(&content)
            } else {
                coverage.native.as_slice()
            };

            for &piece in pieces {
                self.layers.push(HdrLayer {
                    texture: super::hdr::native_texture(surface.id),
                    opaque,
                    above: if opaque { above } else { Rect::default() },
                    buffer,
                    content: piece,
                    transform,
                });
            }
        }
    }

    /// Populates SDR output damage and post-capture veil fills beside HDR outputs.
    pub(super) fn prepare_sdr(&mut self, state: &State) {
        self.sdr_areas.clear();
        self.sdr_damage.clear();
        if state.mixed_hdr() {
            self.sdr_areas.extend(
                state
                    .outputs
                    .iter()
                    .filter(|head| !head.hdr)
                    .map(|head| head.canvas),
            );
            let bounds = state.drawn_area();
            for damage in state.dirty.iter() {
                for &head in &self.sdr_areas {
                    let clipped = damage.clip(head).clip(bounds);
                    if visible(clipped) {
                        self.sdr_damage.push(area(clipped));
                    }
                }
            }
        }

        self.sdr_shade.clear();
        if !super::display::veil_after_capture(state) {
            return;
        }
        for entry in &self.sdr_damage {
            let rect = Rect::new(entry.x, entry.y, entry.width as i32, entry.height as i32);
            for (clipped, alpha) in state.veil_areas(rect) {
                self.sdr_shade
                    .push((area(clipped), [0., 0., 0., f32::from(alpha) / 255.]));
            }
        }
    }
}

/// Whether an opaque "direct" or "copy" image paints every pixel of `damage`
/// in the light pass, as `submit` clips it.
pub(super) fn covered(layers: &[HdrLayer], damage: Rect) -> bool {
    layers
        .iter()
        .any(|layer| layer.opaque && layer.content.clip(damage) == damage)
}

/// Whether the light pass over `pq` draws opaque sources only and nothing reads
/// the light image afterwards: no ICC cube and no sprite over HDR codes.
pub(super) fn encodes_directly(
    layers: &[HdrLayer],
    pq: &[Rect],
    shown: &[Shown],
    icc: bool,
) -> bool {
    let over_codes = shown.iter().any(|item| {
        matches!(
            item,
            Shown::Sprite {
                over_codes: true,
                ..
            }
        )
    });

    let direct = !icc && !over_codes && !blends(layers, pq);
    if direct {
        stilra_sys::opt_active!("hdr-direct-encode");
    }
    direct
}

/// Whether native alpha or a foreground over native HDR needs blending in `pq`.
fn blends(layers: &[HdrLayer], pq: &[Rect]) -> bool {
    layers.iter().any(|layer| {
        let blend = if layer.opaque {
            layer.above
        } else {
            layer.content
        };
        !blend.is_empty() && pq.iter().any(|&damage| visible(blend.clip(damage)))
    })
}

#[cfg(feature = "unit-tests")]
mod blending_tests;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn off_workspace_hdr_native_texture_is_evicted_unless_shown() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let settings = crate::render::output_color::Settings {
            white: Some(203),
            frame_average: None,
            peak: Some(1000.),
            min: None,
            edid_primaries: None,
            tuning: Default::default(),
            monitor: Default::default(),
        };
        crate::render::output_color::start_with_target(
            &mut state,
            settings,
            wm_core::pixels::Pixels::Pending,
        );
        let pq = stilra_color::ColorDescription {
            transfer: stilra_color::Transfer::Pq,
            ..Default::default()
        };
        let id = state.surfaces[1].id;
        {
            let surface = &mut state.surfaces[1];
            surface.mapped = true;
            surface.rect = Some(Rect::new(0, 0, 8, 4));
            surface.image.w = 8;
            surface.image.h = 4;
            surface.image.pixels = crate::state::PixelStorage::new(8 * 4 * 4);
            surface.hints.color = Some(Box::new(
                crate::commit::color::SurfaceColor::described_for_test(pq),
            ));
        }
        crate::render::hdr_surface::import(&mut state, 1);
        crate::render::hdr_surface::plan(&mut state);

        let native = super::super::hdr::native_texture(id);
        assert!(super::super::hdr::native_shown(&state, native));

        // Off-workspace surface (no rect, no visual, no overview, not captured) evicts native.
        state.surfaces[1].rect = None;
        state.surfaces[1].visual = None;
        state.surfaces[1].captured = false;
        assert!(!super::super::hdr::native_shown(&state, native));

        // Capture or overview keeps native resident.
        state.surfaces[1].captured = true;
        assert!(super::super::hdr::native_shown(&state, native));
        state.surfaces[1].captured = false;

        state.model.insert_with_geometry(id, None, None);
        state.cycle_overview();
        assert!(super::super::hdr::native_shown(&state, native));
        state.finish_overview(false);
        state.advance_overview(stilra_sys::time::monotonic_ns() + 10_000_000_000);
        assert!(!state.render.anim.overview.visible());
        assert!(!super::super::hdr::native_shown(&state, native));

        // End-to-end eviction + reveal re-upload on a Vulkan Canvas.
        let Ok(device) = stilra_sys_vulkan::vk::Device::open(0) else {
            return;
        };
        let graphics = std::rc::Rc::new(
            stilra_sys_vulkan::vk::QuadPipelines::new(std::rc::Rc::new(device)).unwrap(),
        );
        let mut canvas = stilra_sys_vulkan::vk::Canvas::new(graphics, 8, 4).unwrap();
        let mut native_images = super::super::hdr::NativeImages::default();
        let mut merged = Vec::new();
        let mut retention = super::super::retention::Retention::default();
        let holds = super::super::shm_holds::Holds::default();

        // Visible: uploads native_texture.
        state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
        {
            let mut uploads = canvas.uploads().unwrap();
            native_images
                .upload(&mut uploads, &state.surfaces[1], None, &mut merged)
                .unwrap();
            drop(uploads.paint().submit().unwrap());
        }
        canvas.reap_completed().unwrap();
        assert!(canvas.has_texture(native));

        // Hidden off-workspace: retain evicts native_texture.
        state.surfaces[1].rect = None;
        retention.prepare(&state, &canvas, &holds);
        {
            let mut uploads = canvas.uploads().unwrap();
            uploads.retain(retention.for_frame(&state));
            drop(uploads.paint().submit().unwrap());
        }
        canvas.reap_completed().unwrap();
        assert!(!canvas.has_texture(native));

        // Revealed again: NativeImages::upload sees fresh=true and re-uploads cleanly.
        state.surfaces[1].rect = Some(Rect::new(0, 0, 8, 4));
        {
            let mut uploads = canvas.uploads().unwrap();
            native_images
                .upload(&mut uploads, &state.surfaces[1], None, &mut merged)
                .unwrap();
            drop(uploads.paint().submit().unwrap());
        }
        canvas.reap_completed().unwrap();
        assert!(canvas.has_texture(native));
    }
}
