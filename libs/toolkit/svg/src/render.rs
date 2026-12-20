//! Tree walk: groups, `use`, clipping, opacity layers and shape painting.

use crate::{
    document::Document,
    geometry::Geometry,
    gradient,
    pixmap::{Pixmap, Source},
    shape,
    style::{Own, Paint, Style, cascade},
    transform::{self, Matrix},
    xml::Element,
};

use stilra_raster::{Cap, FillRule, Mask, Path};

/// Nested `use` and group depth that stops reference cycles.
const MAX_DEPTH: usize = 24;

/// Elements visited (every `use` expansion counts) per document.
const MAX_VISITS: u32 = 100_000;

/// Opacity or clip layers per document.
const MAX_LAYERS: u32 = 1024;

/// Clip path children per document.
const MAX_CLIP_CHILDREN: u32 = 4096;

/// Flattened points, edges, stroke outline commands and crossing-split work per document.
const MAX_CURVE_POINTS: usize = 2 << 20;

/// Canvas pixels touched by fills, paints, layers and clips per document.
const MAX_PIXEL_OPS: u64 = 2_000_000_000;

/// Simultaneous active offscreen layer memory per document (128 MiB).
const MAX_LAYER_BYTES: usize = 128 << 20;

pub struct Renderer<'a, 'd> {
    document: &'d Document<'a>,
    mask: Mask,
    width: u32,
    height: u32,
    depth: usize,
    visits: u32,
    layers: u32,
    clips: u32,
    pixel_ops: u64,
    layer_bytes: usize,
    layer_budget_exceeded: bool,
}

/// Elements that only define content for other elements.
const DEFINITIONS: &[&str] = &[
    "defs",
    "clipPath",
    "mask",
    "linearGradient",
    "radialGradient",
    "pattern",
    "symbol",
    "style",
    "filter",
    "marker",
    "title",
    "desc",
    "metadata",
];

impl<'a, 'd> Renderer<'a, 'd> {
    pub fn new(document: &'d Document<'a>, width: u32, height: u32) -> Self {
        let mut mask = Mask::new(width as usize, height as usize);
        mask.limit_curve_points(MAX_CURVE_POINTS);

        Self {
            document,
            mask,
            width,
            height,
            depth: 0,
            visits: 0,
            layers: 0,
            clips: 0,
            pixel_ops: 0,
            layer_bytes: 0,
            layer_budget_exceeded: false,
        }
    }

    /// Whether a work budget ran out; the picture is then incomplete and must be dropped.
    pub fn exhausted(&self) -> bool {
        self.visits > MAX_VISITS
            || self.layers > MAX_LAYERS
            || self.clips > MAX_CLIP_CHILDREN
            || self.pixel_ops > MAX_PIXEL_OPS
            || self.layer_budget_exceeded
            || self.mask.curve_points_exhausted()
    }

    /// Charges `passes` full-canvas passes against the pixel budget.
    fn charge(&mut self, passes: u64) {
        let canvas = u64::from(self.width) * u64::from(self.height);
        self.pixel_ops = self.pixel_ops.saturating_add(canvas * passes);
    }

    pub fn children(
        &mut self,
        parent: &Element,
        matrix: Matrix,
        style: &Style,
        target: &mut Pixmap,
    ) {
        for child in parent.elements() {
            if self.exhausted() {
                break;
            }

            self.element(child, matrix, style, target);
        }
    }

    fn element(&mut self, element: &Element, matrix: Matrix, parent: &Style, target: &mut Pixmap) {
        if DEFINITIONS.contains(&element.name.as_str()) || self.depth >= MAX_DEPTH {
            return;
        }

        self.visits = self.visits.saturating_add(1);

        if self.exhausted() {
            return;
        }

        let (style, own) = cascade(parent, element, &self.document.sheet);

        if own.hidden || own.filtered {
            return;
        }

        let local = element.attribute("transform").and_then(transform::parse);
        let matrix = matrix.then_after(local.unwrap_or(Matrix::IDENTITY));
        let container = matches!(element.name.as_str(), "g" | "a" | "switch" | "use");

        let overlap = !matches!(style.fill, Paint::None)
            && !matches!(style.stroke, Paint::None)
            && style.stroke_width > 0.
            && style.fill_opacity > 0.
            && style.stroke_opacity > 0.;
        if own.clip_path.is_none() && (!(container || overlap) || own.opacity >= 1.) {
            self.content(element, matrix, &style, own.opacity, target);

            return;
        }

        self.layered(element, matrix, (&style, &own), target);
    }

    /// Draws into a transparent layer, then clips it and applies opacity on composite.
    fn layered(
        &mut self,
        element: &Element,
        matrix: Matrix,
        props: (&Style, &Own),
        target: &mut Pixmap,
    ) {
        let (style, own) = props;
        self.layers = self.layers.saturating_add(1);
        self.charge(3);

        let bytes = (self.width as usize)
            .saturating_mul(self.height as usize)
            .saturating_mul(4);
        let next_bytes = self.layer_bytes.saturating_add(bytes);
        if next_bytes > MAX_LAYER_BYTES {
            self.layer_budget_exceeded = true;
            return;
        }

        if self.exhausted() {
            return;
        }

        self.layer_bytes = next_bytes;
        let mut layer = Pixmap::new(self.width, self.height);
        self.content(element, matrix, style, 1., &mut layer);

        if !self.exhausted() {
            let clip = own
                .clip_path
                .as_deref()
                .and_then(|id| self.clip(id, matrix));

            if !self.exhausted() {
                target.draw_layer(&layer, own.opacity, clip.as_deref());
            }
        }

        drop(layer);
        self.layer_bytes -= bytes;
    }

    fn content(
        &mut self,
        element: &Element,
        matrix: Matrix,
        style: &Style,
        opacity: f32,
        target: &mut Pixmap,
    ) {
        self.depth += 1;

        match element.name.as_str() {
            "g" | "a" | "switch" => self.children(element, matrix, style, target),
            "use" => self.reference(element, matrix, style, target),
            _ => {
                if let Some(geometry) = shape::outline(element, matrix) {
                    self.paint(&geometry, (style, opacity), matrix, target);
                }
            }
        }

        self.depth -= 1;
    }

    fn reference(&mut self, element: &Element, matrix: Matrix, style: &Style, target: &mut Pixmap) {
        let Some(referenced) = element.reference().and_then(|id| self.document.find(id)) else {
            return;
        };

        self.element(referenced, Self::offset(element, matrix), style, target);
    }

    fn offset(element: &Element, matrix: Matrix) -> Matrix {
        let offset = |name: &str| element.attribute(name).and_then(crate::scanner::length);
        matrix.then_after(Matrix::translate(
            offset("x").unwrap_or(0.),
            offset("y").unwrap_or(0.),
        ))
    }

    fn clip_shape<'e>(
        &mut self,
        mut child: &'e Element,
        mut matrix: Matrix,
    ) -> Option<(Geometry, FillRule)>
    where
        'a: 'e,
    {
        for _ in self.depth..MAX_DEPTH {
            let local = child.attribute("transform").and_then(transform::parse);
            matrix = matrix.then_after(local.unwrap_or(Matrix::IDENTITY));
            if child.name != "use" {
                let rule = match child.attribute("clip-rule") {
                    Some("evenodd") => FillRule::EvenOdd,
                    _ => FillRule::NonZero,
                };
                return Some((shape::outline(child, matrix)?, rule));
            }
            self.visits = self.visits.saturating_add(1);
            if self.exhausted() {
                return None;
            }
            matrix = Self::offset(child, matrix);
            child = self.document.find(child.reference()?)?;
        }
        None
    }

    /// Union of the clip path's shapes as coverage; `None` when the path is missing.
    fn clip(&mut self, id: &str, matrix: Matrix) -> Option<Vec<u8>> {
        let clip_path = self.document.find(id).filter(|e| e.name == "clipPath")?;
        let own = clip_path.attribute("transform").and_then(transform::parse);
        let matrix = matrix.then_after(own.unwrap_or(Matrix::IDENTITY));
        let mut coverage = vec![0; self.width as usize * self.height as usize];

        for child in clip_path.elements() {
            // Each child costs a mask fill and a full-canvas union.
            self.visits = self.visits.saturating_add(1);
            self.clips = self.clips.saturating_add(1);
            self.charge(2);

            if self.exhausted() {
                break;
            }

            let Some((geometry, rule)) = self.clip_shape(child, matrix) else {
                continue;
            };

            self.mask.fill(&geometry.path, rule);

            if self.exhausted() {
                break;
            }

            for (total, &value) in coverage.iter_mut().zip(&self.mask.pixels) {
                *total = (*total).max(value);
            }
        }

        Some(coverage)
    }

    fn paint(
        &mut self,
        geometry: &Geometry,
        look: (&Style, f32),
        matrix: Matrix,
        target: &mut Pixmap,
    ) {
        let (style, opacity) = look;

        if !style.visible || self.exhausted() {
            return;
        }

        let fill = self.source(
            &style.fill,
            style,
            style.fill_opacity * opacity,
            geometry,
            matrix,
        );

        if let Some(source) = fill {
            self.charge(2);
            self.mask.fill(&geometry.path, style.fill_rule);

            if self.exhausted() {
                return;
            }

            target.paint(&self.mask.pixels, &source);
        }

        let width = style.stroke_width * matrix.mean_scale();
        let stroke = self.source(
            &style.stroke,
            style,
            style.stroke_opacity * opacity,
            geometry,
            matrix,
        );

        if let Some(source) = stroke.filter(|_| width > 0.) {
            self.charge(2);
            self.stroke_mask(&geometry.path, width, style.line_cap);

            if self.exhausted() {
                return;
            }

            target.paint(&self.mask.pixels, &source);
        }
    }

    fn stroke_mask(&mut self, path: &Path, width: f32, cap: Cap) {
        self.mask.stroke(path, width, cap);
    }

    fn source(
        &self,
        paint: &Paint,
        style: &Style,
        opacity: f32,
        geometry: &Geometry,
        matrix: Matrix,
    ) -> Option<Source> {
        match paint {
            Paint::None => None,
            Paint::Current => Some(Source::Solid(style.color.premultiplied(opacity))),
            Paint::Color(color) => Some(Source::Solid(color.premultiplied(opacity))),
            Paint::Server(id) => {
                gradient::paint(self.document, id, matrix, geometry.bounds, opacity)
            }
        }
    }
}

#[cfg(test)]
mod tests;
