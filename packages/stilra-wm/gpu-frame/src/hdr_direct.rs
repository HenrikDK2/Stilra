//! Which HDR frames skip the light image (`Paint::light_encoded`): every damaged
//! pixel then has one opaque source, so blending in light is not needed. Also holds
//! reusable per-frame scratch storage for `hdr_submit::submit`.
use stilra_sys_vulkan_canvas::{Area, Shown};
use stilra_sys_vulkan_pipelines::shaders::Color;
use wm_color_ops::output_color::OutputColor;
use wm_commit_model::hdr_image::Path;
use wm_core_api::layout::Rect;
use wm_gpu_scene::hdr::shader;
use wm_gpu_scene::scene::area;
use wm_gpu_scene::scene::visible;
use wm_ops_base::idle::veil::IdleVeilState as _;
use wm_render::hdr_shown::HdrShownState;
use wm_render::views::frame::ViewsFrameState as _;
use wm_scene::effects::Scene;
use wm_state::State;

/// One visible output-space HDR surface intersecting this frame's PQ damage.
pub struct HdrLayer {
    pub texture: u32,
    pub opaque: bool,
    pub above: Rect,
    /// Where the native image lies; `content` clips it.
    pub buffer: Rect,
    pub content: Rect,
    pub transform: Color,
}

#[derive(Default)]
pub struct HdrScratch {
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

pub fn with_scratch<R>(action: impl FnOnce(&mut HdrScratch) -> R) -> R {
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
    pub fn prepare(&mut self, state: &State, scene: &Scene<'_>, output: &OutputColor) {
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

            let (Some(path), Some(place)) = (
                image.output_path(),
                wm_state::picture::Placement::of(surface),
            ) else {
                continue;
            };

            let buffer = place.image;
            let content = buffer.clip(place.content);
            if !self.pq.iter().any(|&damage| visible(content.clip(damage))) {
                continue;
            }

            let (_, _, source) = image.native();
            let opaque = path != Path::Over;
            let mut transform = shader(
                &output.surface_transform(source, path == Path::Copy),
                opaque,
            );
            let buffer = image
                .is_gpu()
                .then(|| {
                    let origin = (buffer.x, buffer.y);
                    wm_gpu_scene::shadow::converted_area(surface, origin, &mut transform)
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
                    texture: wm_gpu_scene::hdr::native_texture(surface.id),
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
    pub fn prepare_sdr(&mut self, state: &State) {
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
        if !wm_gpu_paint::display::veil_after_capture(state) {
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
pub fn covered(layers: &[HdrLayer], damage: Rect) -> bool {
    layers
        .iter()
        .any(|layer| layer.opaque && layer.content.clip(damage) == damage)
}

/// Whether the light pass over `pq` draws opaque sources only and nothing reads
/// the light image afterwards: no ICC cube and no sprite over HDR codes.
pub fn encodes_directly(layers: &[HdrLayer], pq: &[Rect], shown: &[Shown], icc: bool) -> bool {
    let over_codes = shown.iter().any(|item| {
        matches!(
            item,
            Shown::Sprite {
                over_codes: true,
                ..
            }
        )
    });

    !icc && !over_codes && !blends(layers, pq)
}

/// Whether native alpha or a foreground over native HDR needs blending in `pq`.
pub fn blends(layers: &[HdrLayer], pq: &[Rect]) -> bool {
    layers.iter().any(|layer| {
        let blend = if layer.opaque {
            layer.above
        } else {
            layer.content
        };
        !blend.is_empty() && pq.iter().any(|&damage| visible(blend.clip(damage)))
    })
}
