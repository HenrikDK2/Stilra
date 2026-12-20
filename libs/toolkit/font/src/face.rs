use crate::Font;
use std::borrow::Cow;

/// Largest supported pixel size.
const MAX_PX: f32 = 1024.;

/// Prepared weight and size. Reuse across lines in the same style.
pub struct Face<'a> {
    pub(crate) font: &'a Font,
    /// Pixel size of one em; positive and at most `MAX_PX`.
    pub(crate) px: f32,
    pub(crate) weight: u16,
    /// Normalized variation coordinates for `weight`, one per `fvar` axis.
    pub(crate) coords: Vec<f32>,
    /// The font at this weight, in the shaping library.
    pub(crate) instance: harfrust::Font,
    /// Shape plans built for this face.
    pub(crate) plans: crate::plan::PlanCache,
    /// Features beyond the font's defaults: glyph-count changes off.
    features: Vec<harfrust::Feature>,
    /// Digits take fixed widths.
    tabular: bool,
}

impl<'a> Face<'a> {
    pub fn new(font: &'a Font, px: f32, weight: u16, tabular: bool) -> Option<Self> {
        if !(0.0..=MAX_PX).contains(&px) || px == 0. {
            return None;
        }

        let coords = font.coords(weight)?;
        let instance = font
            .inner
            .shaper
            .instance_builder()
            .normalized_coords(
                coords
                    .iter()
                    .map(|&c| harfrust::font::NormalizedCoord::from_f32(c)),
            )
            .build();
        let feature =
            |tag: &[u8; 4], value| harfrust::Feature::new(harfrust::Tag::new(tag), value, ..);
        // One glyph per character: no ligatures, composition or mark placement.
        let features: Vec<_> = [
            b"liga", b"clig", b"calt", b"ccmp", b"locl", b"rlig", b"rclt", b"mark", b"mkmk",
        ]
        .iter()
        .map(|tag| feature(tag, 0))
        .collect();

        Some(Self {
            font,
            px,
            weight,
            instance,
            plans: Default::default(),
            features,
            tabular,
            coords,
        })
    }

    /// Whether this face supplies embedded color glyphs.
    pub fn is_color(&self) -> bool {
        self.font.inner.color.is_some()
    }

    /// Features for shaping `run`. Tabular figures reach only ASCII digits: a font's
    /// `tnum` also widens other glyphs, such as Inter's hyphen, `+`, `=` and `:`.
    pub(crate) fn run_features(&self, run: &str) -> Cow<'_, [harfrust::Feature]> {
        if !self.tabular || !run.bytes().any(|byte| byte.is_ascii_digit()) {
            return Cow::Borrowed(&self.features);
        }

        let mut features = self.features.clone();
        let mut digits = run.bytes().enumerate().peekable();
        while let Some((start, byte)) = digits.next() {
            if !byte.is_ascii_digit() {
                continue;
            }
            let mut end = start + 1;
            while digits.next_if(|(_, byte)| byte.is_ascii_digit()).is_some() {
                end += 1;
            }
            // `Feature::new` would drop the last byte: the stored end is exclusive.
            features.push(harfrust::Feature {
                tag: harfrust::Tag::new(b"tnum"),
                value: 1,
                start: start as u32,
                end: end as u32,
            });
        }

        Cow::Owned(features)
    }

    /// Pixels per font design unit.
    #[inline]
    pub(crate) fn scale(&self) -> f32 {
        self.px / self.font.inner.units as f32
    }
}
