//! The native copy of a surface's wide-gamut or HDR image, and which path paints it.
//! Converting, mirroring and painting stay with the compositor.

use std::cell::{Cell, RefCell};
use stilra_color::{ColorDescription, Rows};
use wm_core_api::{layout::Rect, pixels::PixelStorage};
use wm_view_model::coverage;

pub struct Image {
    pub raw: PixelStorage,
    pub raw_rows: Vec<Option<[u8; 4]>>,
    pub source: ColorDescription,
    pub fallback: Option<(bool, u32, Rows)>,
    /// Reference white baked into a relative half-float PQ readback (`f32::to_bits`).
    pub read_white: Option<u32>,
    pub stale: bool,
    /// The renderer converts the sampled buffer; `raw` stays empty (`gpu::converted`).
    pub gpu: bool,
    pub path: Cell<Option<Path>>,
    /// Bounds of SDR drawing above this native image, in output coordinates.
    pub above: Cell<Rect>,
    pub coverage: RefCell<coverage::Coverage>,
    /// A filtered backdrop or a mixed alpha stack still needs the SDR shadow.
    pub shadow: Cell<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Path {
    Fallback,
    Direct,
    Over,
    Copy,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ReadWhite {
    /// Fresh buffer pixels replace `raw`: clear any previous baked `read_white`.
    Clear,
    /// Bufferless commit preserved `raw`: keep existing baked `read_white`.
    Preserve,
    /// Landed relative half-float PQ readback baked at this reference white.
    Baked(f32),
}

impl Path {
    /// Stable names in frame traces.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fallback => "fallback",
            Self::Direct => "direct",
            Self::Over => "over",
            Self::Copy => "copy",
        }
    }
}

impl Image {
    pub fn new(source: ColorDescription) -> Self {
        Self {
            raw: Default::default(),
            raw_rows: Vec::new(),
            source,
            fallback: None,
            read_white: None,
            stale: true,
            gpu: false,
            path: Default::default(),
            above: Default::default(),
            coverage: Default::default(),
            shadow: Default::default(),
        }
    }

    /// Path that paints the native image in output space ("direct", "over" or
    /// "copy"); `None` while the SDR shadow shows it.
    #[inline]
    pub fn output_path(&self) -> Option<Path> {
        self.path.get().filter(|path| *path != Path::Fallback)
    }

    /// Native image words, solid rows and source color description.
    #[inline]
    pub fn native(&self) -> (&[u8], &[Option<[u8; 4]>], &ColorDescription) {
        (&self.raw, &self.raw_rows, &self.source)
    }

    /// Resident bytes of the native copy, for the memory gauges.
    pub fn raw_resident_bytes(&self) -> usize {
        self.raw.resident_bytes()
    }

    pub fn swap(&mut self, pixels: &mut PixelStorage, rows: &mut Vec<Option<[u8; 4]>>) {
        std::mem::swap(&mut self.raw, pixels);
        std::mem::swap(&mut self.raw_rows, rows);
    }

    pub fn shadow_mismatch(&self, ten_bit: bool, white: f32) -> bool {
        let bits = sdr_description(white).luminance.reference_white.to_bits();
        self.fallback
            .as_ref()
            .is_none_or(|(ten, cached, _)| *ten != ten_bit || *cached != bits)
    }

    pub fn note_read_white(&mut self, white: f32) {
        let white = sdr_description(white).luminance.reference_white;
        self.read_white = Some(white.to_bits());
    }

    pub fn read_white_mismatch(&self, white: f32) -> bool {
        let bits = sdr_description(white).luminance.reference_white.to_bits();
        self.read_white.is_some_and(|baked| baked != bits)
    }

    #[inline]
    pub fn shadow_white_for(&self, white: f32) -> f32 {
        self.read_white.map_or(white, f32::from_bits)
    }

    #[cfg(feature = "unit-tests")]
    pub fn read_white(&self) -> Option<f32> {
        self.read_white.map(f32::from_bits)
    }
}

impl Image {
    /// Whether the renderer converts this surface's buffer; no native pixels.
    #[inline]
    pub fn is_gpu(&self) -> bool {
        self.gpu
    }
}

/// Default SDR description anchored to `white` cd/m², clamped defensively.
pub fn sdr_description(white: f32) -> ColorDescription {
    let default = ColorDescription::default();
    let white = if white.is_finite() {
        white.clamp(1., 10_000.)
    } else {
        default.luminance.reference_white
    };

    default.with_reference_white(white)
}
