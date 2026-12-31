//! GPU downscale of fractionally scaled surfaces.
//!
//! A surface whose buffer is larger than its placement keeps only a
//! physical-size render target. Each commit uploads its damage into a
//! transient source texture holding just that window of the buffer; BLIT's
//! cropped bilinear path then resamples it into the target, limited to the
//! physical pixels whose taps lie in the window. The scene draws the target
//! 1:1, so the buffer-size texture no longer stays resident.
use super::blur::begin;
use super::canvas::{Area, Paint};
use super::ffi::*;
use super::pipelines::VK_PIPELINE_BIND_POINT_GRAPHICS;
use super::texture::Texture;
use super::{Canvas, Format, Uploads};
use crate::shaders;
use std::io::{Error, Result};
use std::rc::Rc;

/// Index of BLIT in the quad pipeline arrays.
const BLIT_PIPELINE: usize = 1;

/// One downscale of texture `id`: `window` of the `buffer`-size image is
/// uploaded and resampled into a `physical`-size target.
#[derive(Clone, Copy)]
pub struct Downscale {
    pub buffer: (u32, u32),
    pub physical: (u32, u32),
    pub alpha: bool,
    /// Buffer area the upload writes besides the commits waiting for `id`;
    /// ignored while the target is missing, when the whole buffer must be written.
    pub window: Option<Area>,
}

/// What a downscale of a texture starts from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DownscaleSource {
    /// Its physical target: uploads need only write their damage.
    Target,
    /// Its buffer-size texture, resampled whole and then retired.
    Native,
    /// Nothing: the upload must write the whole buffer.
    Missing,
}

impl Canvas {
    /// Source size of the submitted downscale target at the given physical size.
    pub fn downscale_buffer(&self, id: u32, (width, height): (u32, u32)) -> Option<(u32, u32)> {
        self.textures
            .get(&id)
            .filter(|t| t.is_target(width, height) && !self.created.contains(&id))
            .and_then(|t| t.downscaled())
    }

    /// Whether `id` holds a submitted downscale target of the requested physical size.
    pub fn downscale_target_matches(&self, id: u32, size: (u32, u32)) -> bool {
        self.downscale_buffer(id, size).is_some()
    }

    /// Which texture a downscale of `id` per `spec` would start from.
    pub fn downscale_source(&self, id: u32, spec: &Downscale) -> DownscaleSource {
        match self.textures.get(&id) {
            Some(texture)
                if texture.is_target(spec.physical.0, spec.physical.1)
                    && texture.downscaled() == Some(spec.buffer) =>
            {
                DownscaleSource::Target
            }
            Some(texture) if native(texture, spec) => DownscaleSource::Native,
            _ => DownscaleSource::Missing,
        }
    }

    fn retire(&mut self, texture: Rc<Texture>) {
        if texture.recorded(self.recording) {
            self.retired.push(texture);
        }
    }
}

impl Uploads<'_> {
    /// See [`Canvas::downscale_source`].
    pub fn downscale_source(&self, id: u32, spec: &Downscale) -> DownscaleSource {
        self.canvas.downscale_source(id, spec)
    }

    /// Runs `upload` against a source texture standing in for `id` at buffer
    /// size, then resamples what it wrote into `id`'s physical target. A
    /// buffer-size texture already at `id` serves as the source and is retired.
    pub fn downscale(
        &mut self,
        id: u32,
        spec: Downscale,
        upload: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let canvas = &mut *self.canvas;
        let (width, height) = spec.physical;
        let mut target = None;
        let mut whole = None;
        match canvas.textures.remove(&id) {
            Some(old) if old.is_target(width, height) && old.downscaled() == Some(spec.buffer) => {
                target = Some(old)
            }
            Some(old) if native(&old, &spec) => whole = Some(old),
            Some(old) => canvas.retire(old),
            None => {}
        }

        let whole_buffer = area(spec.buffer);
        let source = match whole {
            Some(whole) => whole,
            None => {
                let (_, pending) = canvas.commit_extent(id);
                let window = match (target.is_some(), union(spec.window, pending)) {
                    (true, Some(window)) => clip(window, whole_buffer),
                    (true, None) => {
                        // Nothing to resample: the upload has nothing to write either.
                        canvas
                            .textures
                            .insert(id, target.expect("matched as present"));
                        return upload(self);
                    }
                    (false, _) => whole_buffer,
                };

                let graphics = canvas.graphics.clone();
                let mut source = Texture::new(
                    graphics,
                    window.width,
                    window.height,
                    spec.alpha,
                    Format::AR24,
                    false,
                )?;
                source.set_window(window, spec.buffer);
                // SAFETY: the slot's command buffer is recording and no render pass is open.
                unsafe { source.initialize(canvas.slot.command, canvas.recording) };
                Rc::new(source)
            }
        };
        let full = !source.windowed() || target.is_none();
        canvas.textures.insert(id, source.clone());

        let uploaded = upload(self);
        let canvas = &mut *self.canvas;
        canvas.textures.remove(&id);
        let written = source.take_written();
        if let Err(error) = uploaded {
            canvas.retire(source);
            if let Some(target) = target {
                canvas.textures.insert(id, target);
            }
            return Err(error);
        }

        let target = match target {
            Some(target) => target,
            None => {
                let graphics = canvas.graphics.clone();
                let target = Texture::target(graphics, width, height)?;
                target.set_downscaled(spec.buffer);
                // SAFETY: the slot's command buffer is recording and no render pass is open.
                unsafe { target.initialize(canvas.slot.command, canvas.recording) };
                canvas.created.push(id);
                Rc::new(target)
            }
        };
        let scissors: Vec<Area> = if full {
            vec![area(spec.physical)]
        } else {
            written
                .iter()
                .filter_map(|&rect| inner(rect, spec.buffer, spec.physical))
                .collect()
        };
        let drawn = if scissors.is_empty() {
            Ok(())
        } else {
            draw(canvas, &source, &target, spec, &scissors)
        };
        canvas.textures.insert(id, target);
        canvas.retire(source);
        drawn
    }
}

/// Physical scissors of one downscale: the whole target, or what `written` reaches.
pub(super) fn scissors(
    full: bool,
    written: &[Area],
    buffer: (u32, u32),
    physical: (u32, u32),
) -> impl Iterator<Item = Area> {
    let scissors: Vec<Area> = if full {
        vec![area(physical)]
    } else {
        written
            .iter()
            .filter_map(|&rect| inner(rect, buffer, physical))
            .collect()
    };
    scissors.into_iter()
}

/// Records BLIT resampling `source` into `target` inside `scissors`.
fn draw(
    canvas: &mut Canvas,
    source: &Texture,
    target: &Texture,
    spec: Downscale,
    scissors: &[Area],
) -> Result<()> {
    let recording = canvas.recording;
    let graphics = canvas.graphics.clone();
    let command = canvas.slot.command;
    let (width, height) = spec.physical;
    let extent = Extent2D { width, height };
    let set = source.set(recording);
    let origin = source.window_origin();
    let blit = shaders::Blit {
        edge_image: [0.; 4],
        opacity: 1.0,
        signal_gain: 1.0,
        crop: [
            -origin.0,
            -origin.1,
            spec.buffer.0 as i32,
            spec.buffer.1 as i32,
        ],
    };

    // SAFETY: `command` is recording outside a render pass; the target is initialized.
    unsafe { target.attachment_barrier(command, recording, true) };
    begin(
        canvas,
        graphics.layer_pass,
        target.framebuffer(),
        Rect2D {
            offset: Offset2D::default(),
            extent,
        },
    );

    let functions = &graphics.functions;
    // SAFETY: the pass on the target's framebuffer is active; the set samples
    // an image in GENERAL layout the canvas keeps alive through completion, and
    // the push matches BLIT's layout.
    unsafe {
        (functions.bind_pipeline)(
            command,
            VK_PIPELINE_BIND_POINT_GRAPHICS,
            graphics.opaque[BLIT_PIPELINE],
        );
        graphics.bind_sets(command, graphics.layout, &[set]);
        graphics.push_fragment(command, graphics.layout, &blit);
    }

    let mut paint = Paint::new(canvas, (0, 0), extent);
    // SAFETY: the pipeline and sets above remain bound throughout this pass.
    let drawn = unsafe { paint.draw_clips(area(spec.physical), scissors.iter().copied()) };
    // SAFETY: `begin` began exactly one inline subpass.
    unsafe { (functions.end_pass)(command) };
    // SAFETY: `command` is recording outside a render pass; the target is initialized.
    unsafe { target.attachment_barrier(command, recording, false) };
    drawn.map_err(|_| Error::other("invalid downscale scissor"))
}

/// Whether `texture` is a whole buffer-size image a downscale can start from.
fn native(texture: &Texture, spec: &Downscale) -> bool {
    texture.framebuffer().is_null()
        && !texture.windowed()
        && texture.dimensions == (spec.buffer.0, spec.buffer.1, spec.alpha)
        && texture.format == Format::AR24.raw()
}

fn union(first: Option<Area>, second: Option<Area>) -> Option<Area> {
    let (first, second) = match (first, second) {
        (Some(first), Some(second)) => (first, second),
        (first, second) => return first.or(second),
    };
    let (x, y) = (first.x.min(second.x), first.y.min(second.y));
    let right = (first.x + first.width as i32).max(second.x + second.width as i32);
    let bottom = (first.y + first.height as i32).max(second.y + second.height as i32);
    Some(Area {
        x,
        y,
        width: (right - x) as u32,
        height: (bottom - y) as u32,
    })
}

fn clip(area: Area, bounds: Area) -> Area {
    let (x, y) = (area.x.max(bounds.x), area.y.max(bounds.y));
    let right = (area.x + area.width as i32).min(bounds.x + bounds.width as i32);
    let bottom = (area.y + area.height as i32).min(bounds.y + bounds.height as i32);
    Area {
        x,
        y,
        width: (right - x).max(1) as u32,
        height: (bottom - y).max(1) as u32,
    }
}

fn area((width, height): (u32, u32)) -> Area {
    Area {
        x: 0,
        y: 0,
        width,
        height,
    }
}

/// Physical pixels of a `buffer` → `physical` downscale whose bilinear taps
/// all lie in buffer area `rect`; edges of the buffer clamp, so they count as
/// inside. None when no pixel qualifies.
pub fn inner(rect: Area, buffer: (u32, u32), physical: (u32, u32)) -> Option<Area> {
    let axis = |start: i32, len: u32, buffer: u32, physical: u32| {
        let scale = f64::from(buffer) / f64::from(physical);
        let end = i64::from(start) + i64::from(len);
        let first = if start <= 0 {
            0
        } else {
            ((f64::from(start) + 1.0) / scale - 0.5).ceil() as i64
        };
        let last = if end >= i64::from(buffer) {
            i64::from(physical)
        } else {
            ((end as f64 - 1.0) / scale - 0.5).ceil() as i64
        };
        let (first, last) = (first.max(0), last.min(i64::from(physical)));
        (last > first).then_some((first as i32, (last - first) as u32))
    };
    let (x, width) = axis(rect.x, rect.width, buffer.0, physical.0)?;
    let (y, height) = axis(rect.y, rect.height, buffer.1, physical.1)?;
    Some(Area {
        x,
        y,
        width,
        height,
    })
}

#[cfg(test)]
mod tests;
