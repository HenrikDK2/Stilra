use std::ops::Range;

/// Vector outline built from move, line, curve and close commands in device pixels.
#[derive(Default, Debug)]
pub struct Path {
    pub(crate) commands: Vec<Command>,
}

/// One path command. Coordinates are listed as control points first, end point last.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    /// Start a new contour at `(x, y)`.
    Move(f32, f32),
    /// Straight line to `(x, y)`.
    Line(f32, f32),
    /// Quadratic Bézier: control point, then end point.
    Quad(f32, f32, f32, f32),
    /// Cubic Bézier: first control point, second control point, then end point.
    Cubic(f32, f32, f32, f32, f32, f32),
    /// Close the current contour back to its start.
    Close,
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::Move(x, y));
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::Line(x, y));
    }

    pub fn quad_to(&mut self, control_x: f32, control_y: f32, x: f32, y: f32) {
        self.commands
            .push(Command::Quad(control_x, control_y, x, y));
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "public API mirrors the six cubic coordinates; grouping would change callers"
    )]
    pub fn cubic_to(
        &mut self,
        control1_x: f32,
        control1_y: f32,
        control2_x: f32,
        control2_y: f32,
        x: f32,
        y: f32,
    ) {
        self.commands.push(Command::Cubic(
            control1_x, control1_y, control2_x, control2_y, x, y,
        ));
    }

    pub fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}

/// Rule deciding which winding numbers count as inside a path.
#[derive(Clone, Copy)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

impl FillRule {
    /// Whether a point with winding number `winding` is inside the filled area.
    #[inline]
    pub(crate) fn is_inside(self, winding: i32) -> bool {
        match self {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => winding % 2 != 0,
        }
    }
}

/// 8-bit coverage mask with the scratch state needed to fill and stroke paths into it.
#[derive(Default)]
pub struct Mask {
    /// Made by the first drawing. Glyph and label caches hold hundreds of finished masks,
    /// which need none.
    pub(crate) scratch: Option<Box<Scratch>>,
    pub width: usize,
    pub height: usize,
    /// Row-major coverage, `width * height` bytes, 255 is fully covered.
    pub pixels: Vec<u8>,
}

/// Buffers that drawing into a mask reuses.
#[derive(Default)]
pub(crate) struct Scratch {
    /// Mask for multi-pass effects.
    pub(crate) temp: Vec<u8>,
    /// Running column sums for blur effects.
    pub(crate) sums: Vec<u64>,
    pub(crate) stroke: crate::stroke::Stroke,
    pub(crate) scan: crate::scan::Scan,
}

impl Mask {
    /// Shares `points` of curve flattening, stroke outline, and scanline crossing-split work
    /// across every later fill and stroke; once spent, rasterization aborts early and
    /// `curve_points_exhausted` returns `true`.
    pub fn limit_curve_points(&mut self, points: usize) {
        self.scratch.get_or_insert_default().scan.allowance = Some(points);
    }

    /// Whether the allowance set by `limit_curve_points` has run out.
    pub fn curve_points_exhausted(&self) -> bool {
        let scratch = self.scratch.as_ref();
        scratch.is_some_and(|scratch| scratch.scan.allowance == Some(0))
    }

    /// Horizontal bounds of pixels with at least the requested coverage.
    pub fn horizontal_ink(&self, minimum: u8) -> Option<Range<i32>> {
        let mut left = self.width;
        let mut right = 0;

        for row in self.pixels.chunks(self.width.max(1)) {
            if let Some(first) = row.iter().position(|&pixel| pixel >= minimum) {
                left = left.min(first);
                right = right.max(
                    row.iter()
                        .rposition(|&pixel| pixel >= minimum)
                        .expect("the row has a covered pixel")
                        + 1,
                );
            }
        }

        (left < right).then_some(left as i32..right as i32)
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        self.pixels.resize(width * height, 0);
        self.width = width;
        self.height = height;
    }

    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
            scratch: None,
        }
    }

    /// Frees the fill, stroke and effect scratch buffers and keeps only the
    /// coverage, for masks that are retained after drawing (glyph caches).
    /// ```text
    /// let mut mask = stilra_raster::Mask::new(4, 4);
    /// mask.release_scratch();
    /// assert_eq!(mask.pixels.len(), 16);
    /// ```
    pub fn release_scratch(&mut self) {
        self.scratch = None;
    }

    /// Fills `path` and returns the columns that can have coverage; the others are clear.
    pub fn fill(&mut self, path: &Path, rule: FillRule) -> Range<usize> {
        self.fill_corners(path, rule, (self.width, self.height))
    }

    /// Fills `path` as drawn in an `area` at least as large as this mask. The mask takes
    /// half of its columns from each side and half of its rows from the top and the bottom;
    /// the middle is left out. For shapes that are straight there. Returns the columns of the
    /// area that can have coverage.
    pub fn fill_corners(
        &mut self,
        path: &Path,
        rule: FillRule,
        area: (usize, usize),
    ) -> Range<usize> {
        let scan = &mut self.scratch.get_or_insert_default().scan;
        let kept = (self.width, self.height);
        scan.fill(path, rule, area, kept, &mut self.pixels)
    }
}
