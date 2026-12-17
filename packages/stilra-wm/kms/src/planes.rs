//! Per-frame plane assignment: a pure, device-free planner.
//!
//! Each frame the scene becomes a bottom-to-top list of [`Layer`]s. The planner puts a
//! covering opaque layer on the primary plane (direct scanout), opaque layers above the
//! composed content on overlay planes, and the pointer sprite on the cursor plane.
//! Everything else is composed into the primary plane. KMS fills [`PlaneModel`] from
//! device caps; headless uses the fake model from `--planes` (see `model.rs`).
use wm_core::layout::Rect;

mod candidate;
mod model;
pub use candidate::Candidate;

/// Most overlay planes the planner assigns per output.
pub const MAX_OVERLAYS: usize = 4;

pub const LINEAR: u64 = 0;

/// A buffer layout a plane can scan out: DRM fourcc code (ASCII) and modifier.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Format {
    pub fourcc: [u8; 4],
    pub modifier: u64,
}

impl Format {
    pub const fn linear(fourcc: &[u8; 4]) -> Self {
        Self {
            fourcc: *fourcc,
            modifier: LINEAR,
        }
    }
}

use wayland_protocols::wp::color_representation::v1::server::wp_color_representation_surface_v1::{
    Coefficients, Range,
};

/// Paths that need real KMS hardware to confirm stay off unless `STILRA_OPT_HW=1`; the
/// cloud cannot measure them, so shipping builds keep the established behaviour.
pub fn hardware_unverified() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("STILRA_OPT_HW").is_some_and(|value| value == "1"))
}

pub type VideoColor = (Coefficients, Range);

/// What one hardware plane accepts.
pub struct PlaneCaps {
    /// Current KMS YCbCr encoding and range. Unknown settings require composition.
    pub yuv: Option<VideoColor>,
    pub formats: Vec<Format>,
    /// The plane may scale its source to a destination of another size.
    pub scale: bool,
    /// Largest destination the plane shows; cursor planes are small.
    pub max_size: (i32, i32),
    /// The plane can show shm buffers. KMS overlay and cursor planes need a dma-buf; the
    /// KMS primary plane shows shm by copying it into the scanout buffer.
    pub shm: bool,
    /// The plane blends per-pixel alpha with the planes below: it has a "pixel blend mode"
    /// whose active value is "Pre-multiplied", the Wayland buffer convention.
    pub blend: bool,
}

impl PlaneCaps {
    fn accepts(&self, format: Format) -> bool {
        self.formats.contains(&format)
    }
}

/// One plane of an output's [`PlaneModel`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Primary,
    /// Index into [`PlaneModel::overlays`].
    Overlay(u8),
    Cursor,
}

/// The planes of one output.
pub struct PlaneModel {
    pub primary: PlaneCaps,
    /// Overlay planes, topmost (highest zpos) first.
    pub overlays: Vec<PlaneCaps>,
    pub cursor: Option<PlaneCaps>,
    /// Formats a plane refused at import or test time; never planned on that plane again.
    pub rejected: Vec<(Slot, Format)>,
    /// Planes accept every modifier of their formats: fake caps for tiled client buffers
    /// (`--planes tiled`), whose modifiers depend on the GPU.
    pub any_modifier: bool,
}

/// One visible surface image, in output coordinates.
pub struct Layer {
    pub yuv: Option<VideoColor>,
    pub id: u32,
    /// Destination on the output, clipped to the output bounds.
    pub rect: Rect,
    /// Buffer pixels shown in `rect`.
    pub source: (i32, i32),
    pub format: Format,
    /// Every pixel in `rect` is opaque and shown at full opacity.
    pub opaque: bool,
    /// The display can show the buffer as is: no effects, transform or colour conversion.
    pub plain: bool,
    /// The buffer is a client dma-buf, not shm.
    pub dmabuf: bool,
}

/// The pointer sprite.
#[derive(Clone, Copy)]
pub struct Cursor {
    pub rect: Rect,
    pub format: Format,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Primary {
    /// The primary plane scans out this surface's buffer; nothing is composed.
    Scanout(u32),
    Compose,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CursorPath {
    Plane,
    Compose,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Overlay {
    /// Index into [`PlaneModel::overlays`].
    pub plane: u8,
    pub surface: u32,
}

/// One frame's plane assignment.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub primary: Primary,
    /// Assigned overlays, topmost first; the first `None` ends the list.
    pub overlays: [Option<Overlay>; MAX_OVERLAYS],
    pub cursor: CursorPath,
    /// Layers composed into the primary plane, beside the background.
    pub composed: u16,
}

impl PlaneModel {
    /// Whether plane `slot` with `caps` can show `layer` unchanged.
    fn fits(&self, slot: Slot, caps: &PlaneCaps, layer: &Layer) -> bool {
        let same_size = layer.source == (layer.rect.w, layer.rect.h);

        layer.plain
            && (layer.yuv.is_none() || matches!(slot, Slot::Overlay(_)) && layer.yuv == caps.yuv)
            && (caps.shm || layer.dmabuf)
            && (caps.accepts(layer.format)
                || self.any_modifier && caps.accepts(Format::linear(&layer.format.fourcc)))
            && !self.rejected.contains(&(slot, layer.format))
            && (caps.scale || same_size)
            && layer.rect.w <= caps.max_size.0
            && layer.rect.h <= caps.max_size.1
    }

    fn cursor_path(&self, cursor: Option<Cursor>) -> CursorPath {
        let Some(cursor) = cursor else {
            return CursorPath::Hidden;
        };

        let on_plane = self.cursor.as_ref().is_some_and(|caps| {
            caps.accepts(cursor.format)
                && !self.rejected.contains(&(Slot::Cursor, cursor.format))
                && cursor.rect.w <= caps.max_size.0
                && cursor.rect.h <= caps.max_size.1
        });

        if on_plane {
            CursorPath::Plane
        } else {
            CursorPath::Compose
        }
    }

    /// The first overlay plane below every used one whose caps fit `layer`.
    ///
    /// Layers are assigned top to bottom and overlays are sorted topmost first, so a
    /// lower layer must take a later plane to keep the stacking order.
    fn free_overlay(&self, layer: &Layer, used: &[Option<Overlay>]) -> Option<u8> {
        // A translucent layer needs a plane that blends its alpha.
        let needs_blend = !layer.opaque;

        let first_free = used
            .iter()
            .flatten()
            .map(|overlay| usize::from(overlay.plane) + 1)
            .max()
            .unwrap_or(0);

        self.overlays
            .iter()
            .take(MAX_OVERLAYS)
            .enumerate()
            .skip(first_free)
            .find(|&(index, caps)| {
                (!needs_blend || caps.blend) && self.fits(Slot::Overlay(index as u8), caps, layer)
            })
            .map(|(index, _)| index as u8)
    }
}

fn overlaps(first: Rect, second: Rect) -> bool {
    !first.clip(second).is_empty()
}

/// Assigns `layers` (bottom to top) to the planes of `model` for an output of `bounds`.
///
/// `composed_above` is caller-owned scratch, reused across frames so planning does not
/// allocate. A layer may leave composition only when no composed content above it
/// overlaps it: planes stack above the primary plane, so composed pixels on top of an
/// overlay would be hidden.
pub fn plan(
    model: &PlaneModel,
    bounds: Rect,
    layers: &[Layer],
    cursor: Option<Cursor>,
    composed_above: &mut Vec<Rect>,
) -> Plan {
    composed_above.clear();

    let cursor_path = model.cursor_path(cursor);

    if cursor_path == CursorPath::Compose {
        composed_above.extend(cursor.map(|cursor| cursor.rect));
    }

    let mut result = Plan {
        primary: Primary::Compose,
        overlays: [None; MAX_OVERLAYS],
        cursor: cursor_path,
        composed: 0,
    };

    let mut overlay_count = 0;

    for layer in layers.iter().rev() {
        if layer.rect.is_empty() {
            continue;
        }

        let hidden_by_composition = composed_above
            .iter()
            .any(|&rect| overlaps(rect, layer.rect));

        // A covering opaque layer hides everything below it.
        if layer.opaque && layer.rect == bounds && layer.yuv.is_none() {
            if !hidden_by_composition && model.fits(Slot::Primary, &model.primary, layer) {
                result.primary = Primary::Scanout(layer.id);
            } else {
                result.composed += 1;
            }

            break;
        }

        let blendable = !layer.opaque
            && layer.format.fourcc[0] == b'A'
            && hardware_unverified()
            // opt-switch: owner=lead since=2026-12-17
            && stilra_sys::opt!("overlay-translucent-blend");
        let overlay =
            ((layer.opaque || blendable) && !hidden_by_composition && overlay_count < MAX_OVERLAYS)
                .then(|| model.free_overlay(layer, &result.overlays))
                .flatten();

        if let Some(plane) = overlay {
            if !layer.opaque {
                stilra_sys::opt_active!("overlay-translucent-blend");
            }

            result.overlays[overlay_count] = Some(Overlay {
                plane,
                surface: layer.id,
            });
            overlay_count += 1;
        } else {
            result.composed += 1;
            composed_above.push(layer.rect);
        }
    }

    result
}

impl std::fmt::Display for Plan {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.primary {
            Primary::Scanout(id) => write!(out, "primary=scanout:{id}")?,
            Primary::Compose => write!(out, "primary=compose")?,
        }

        write!(out, " overlays=")?;

        let mut overlays = self.overlays.iter().flatten().peekable();

        if overlays.peek().is_none() {
            write!(out, "-")?;
        }

        for (index, overlay) in overlays.enumerate() {
            let separator = if index == 0 { "" } else { "," };
            write!(out, "{separator}{}:{}", overlay.plane, overlay.surface)?;
        }

        let cursor = match self.cursor {
            CursorPath::Plane => "plane",
            CursorPath::Compose => "compose",
            CursorPath::Hidden => "hidden",
        };

        write!(out, " cursor={cursor} composed={}", self.composed)
    }
}

pub struct Planner {
    model: PlaneModel,
    /// Per-frame scratch, kept so planning does not allocate.
    layers: Vec<Layer>,
    composed_above: Vec<Rect>,
    /// Output bounds of the last plan.
    bounds: Rect,
    current: Option<Plan>,
    /// `Cursor::generation` the plan was made for: a bigger image leaves the plane.
    cursor_generation: u64,
}

impl Planner {
    pub fn new(model: PlaneModel) -> Box<Self> {
        Box::new(Self {
            model,
            layers: Vec::new(),
            composed_above: Vec::new(),
            bounds: Rect::new(0, 0, 0, 0),
            current: None,
            cursor_generation: 0,
        })
    }

    /// Whether the cursor image changed since the last plan; a size change can move the
    /// cursor between its plane and composition.
    #[inline]
    pub fn cursor_changed(&self, generation: u64) -> bool {
        self.cursor_generation != generation
    }

    /// Size of the cursor plane's buffers; `None` without a cursor plane.
    #[inline]
    pub fn cursor_buffer_size(&self) -> Option<(i32, i32)> {
        self.model.cursor.as_ref().map(|caps| caps.max_size)
    }

    /// The plan traced last, if the planner ran.
    #[inline]
    pub fn current(&self) -> Option<Plan> {
        self.current
    }

    /// The layer of surface `id` in the last plan.
    #[inline]
    pub fn layer(&self, id: u32) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == id)
    }

    /// Never plan `format` on plane `slot` again; the next frame replans.
    pub fn reject(&mut self, slot: Slot, format: Format) {
        if !self.model.rejected.contains(&(slot, format)) {
            self.model.rejected.push((slot, format));
        }
    }

    /// Starts a frame: the emptied layer list the caller fills bottom to top.
    #[inline]
    pub fn begin(&mut self) -> &mut Vec<Layer> {
        self.layers.clear();
        &mut self.layers
    }

    /// Plans the layers of [`Self::begin`] with the pointer `cursor` of image `generation`
    /// on an output of `bounds`. Returns the plan when it differs from the last one.
    pub fn finish(&mut self, bounds: Rect, cursor: Cursor, generation: u64) -> Option<Plan> {
        let next = plan(
            &self.model,
            bounds,
            &self.layers,
            Some(cursor),
            &mut self.composed_above,
        );
        self.cursor_generation = generation;
        self.bounds = bounds;

        if self.current == Some(next) {
            return None;
        }

        self.current = Some(next);

        Some(next)
    }
}
