use crate::font::GLYPHS;
use crate::step::Step;

/// Pixels per glyph column including the one-column gap.
const GLYPH_ADVANCE: usize = 6;
const GLYPH_COLUMNS: usize = 5;
/// Mask of the leftmost glyph column within a five-bit scanline.
const GLYPH_LEFT_BIT: u8 = 1 << (GLYPH_COLUMNS - 1);
/// SDR text gray when no PQ signal is available.
const SDR_INK: u8 = 180;
/// White level used to encode the paper-white and peak patterns.
const PAPER_WHITE_REFERENCE_NITS: f32 = 400.;
const PEAK_MIN_WHITE_NITS: f32 = 1200.;
/// Number of patches in the peak and black-level ramps.
const RAMP_PATCHES: usize = 9;
/// Steps between adjacent patches of the paper-white ramp.
const PAPER_RAMP_DIVISIONS: usize = 16;
/// Black-level ramp spacing in thousandths of a nit.
const BLACK_STEP_MILLINITS: i32 = 50;
const BLACK_FIRST_MIN_MILLINITS: i32 = 0;
const BLACK_FIRST_MAX_MILLINITS: i32 = 600;
const BLACK_FIRST_OFFSET_MILLINITS: i32 = 200;

pub(crate) struct Canvas<'a> {
    pub(crate) pixels: &'a mut stilra_app::OutputMemory,
    pub(crate) width: usize,
    pub(crate) height: usize,
}

impl Canvas<'_> {
    pub(crate) fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, gray: u8) {
        self.fill(x, y, w, h, u32::from(gray) * 0x010101);
    }

    /// Fills a rectangle with the XRGB8888 pixel `color`.
    pub(crate) fn fill(
        &mut self,
        x: usize,
        y: usize,
        rect_width: usize,
        rect_height: usize,
        color: u32,
    ) {
        for row in y..(y + rect_height).min(self.height) {
            let row_start = row * self.width;
            let left = x.min(self.width);
            let right = (x + rect_width).min(self.width);

            self.pixels
                .fill_pixels(row_start + left, right - left, color);
        }
    }

    /// Draws horizontally centered text out of glyph-sized blocks.
    pub(crate) fn text(&mut self, text: &str, y: usize, scale: usize, gray: u8) {
        let text_width = text.len() * GLYPH_ADVANCE * scale;
        let left = self.width.saturating_sub(text_width) / 2;

        self.text_at(text, left, y, scale, gray);
    }

    /// Draws text out of glyph-sized blocks with its top-left corner at `left`, `y`.
    pub(crate) fn text_at(&mut self, text: &str, left: usize, y: usize, scale: usize, gray: u8) {
        for (index, character) in text.bytes().enumerate() {
            let glyph = &GLYPHS[(character - b' ') as usize];

            for (row, bits) in glyph.iter().enumerate() {
                for column in 0..GLYPH_COLUMNS {
                    if bits & (GLYPH_LEFT_BIT >> column) == 0 {
                        continue;
                    }

                    self.rect(
                        left + (index * GLYPH_ADVANCE + column) * scale,
                        y + row * scale,
                        scale,
                        scale,
                        gray,
                    );
                }
            }
        }
    }
}

/// One vertical bar of a pattern, with horizontal extent relative to the pattern.
struct Patch {
    left: usize,
    right: usize,
    nits: f32,
    /// SDR white level the patch is encoded against; ignored for PQ.
    white_nits: f32,
}

/// Encodes `nits` as an 8-bit gray, PQ or sRGB relative to `white_nits`.
fn signal(nits: f32, white_nits: f32, pq: bool) -> u8 {
    let encoded = if pq {
        stilra_color::pq_encode(nits)
    } else {
        let linear = (nits / white_nits).clamp(0., 1.);

        if linear <= 0.0031308 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1. / 2.4) - 0.055
        }
    };

    (encoded * 255.).round() as u8
}

fn label(step: Step, values: [i32; 3]) -> String {
    match step {
        Step::SdrMatch => format!("SDR white   {} nits", values[0]),
        Step::PaperWhite => format!("Paper white   {} nits", values[0]),
        Step::Peak => format!("Peak   {} nits", values[1]),
        Step::BlackLevel => format!("Black level   {:.3} nits", values[2] as f32 / 1000.),
    }
}

fn instruction(step: Step) -> &'static str {
    match step {
        Step::SdrMatch => "Match this to the same desktop in SDR mode",
        Step::PaperWhite => "Pick comfortable paper white",
        Step::Peak => "Find where the bright steps merge",
        Step::BlackLevel => "Mark the first visible step",
    }
}

fn continue_hint(step: Step) -> &'static str {
    if step.next().is_none() {
        "Return finish"
    } else {
        "Return next"
    }
}

/// Left half is the current paper white; the right half ramps up quadratically.
fn paper_white_patch(index: usize, width: usize, values: [i32; 3]) -> Patch {
    if index == 0 {
        return Patch {
            left: 0,
            right: width / 2,
            nits: values[0] as f32,
            white_nits: PAPER_WHITE_REFERENCE_NITS,
        };
    }

    let ramp_fraction = index as f32 / (RAMP_PATCHES - 1) as f32;

    Patch {
        left: width / 2 + (index - 1) * width / PAPER_RAMP_DIVISIONS,
        right: width / 2 + index * width / PAPER_RAMP_DIVISIONS,
        nits: ramp_fraction.powi(2) * PAPER_WHITE_REFERENCE_NITS,
        white_nits: PAPER_WHITE_REFERENCE_NITS,
    }
}

/// Patches from 80% to 120% of the peak value in 5% steps.
fn peak_patch(index: usize, width: usize, values: [i32; 3]) -> Patch {
    let peak = values[1] as f32;

    Patch {
        left: index * width / RAMP_PATCHES,
        right: (index + 1) * width / RAMP_PATCHES,
        nits: peak * (0.8 + index as f32 * 0.05),
        white_nits: (peak * 1.05).max(PEAK_MIN_WHITE_NITS),
    }
}

/// Millinits of the first black-level patch, centered on the current value where possible.
fn first_black_millinits(values: [i32; 3]) -> i32 {
    (values[2] - BLACK_FIRST_OFFSET_MILLINITS)
        .clamp(BLACK_FIRST_MIN_MILLINITS, BLACK_FIRST_MAX_MILLINITS)
}

fn black_level_patch(index: usize, width: usize, values: [i32; 3]) -> Patch {
    let millinits = first_black_millinits(values) + index as i32 * BLACK_STEP_MILLINITS;

    Patch {
        left: index * width / RAMP_PATCHES,
        right: (index + 1) * width / RAMP_PATCHES,
        nits: millinits as f32 / 1000.,
        white_nits: values[0] as f32,
    }
}

/// Paints one calibration screen into `pixels` (`width` x `height`, XRGB8888).
pub fn paint(
    pixels: &mut stilra_app::OutputMemory,
    width: usize,
    height: usize,
    step: Step,
    values: [i32; 3],
    pq: bool,
    options: stilra_color::Options,
) {
    let mut canvas = Canvas {
        pixels,
        width,
        height,
    };

    let scale = (width / 260).min(height / 130).clamp(1, 5);
    let pattern_x = width / 16;
    let pattern_width = width - 2 * pattern_x;
    let pattern_y = height / 3;
    let pattern_height = height / 4;

    // New SHM slots start black. Only clear areas a previous pattern in this
    // slot could have touched and the current pattern might not overwrite.
    for y in [height / 12, height / 5, height * 2 / 3, height * 9 / 10] {
        canvas.rect(0, y, width, GLYPHS[0].len() * scale, 0);
    }

    canvas.rect(
        pattern_x,
        pattern_y + pattern_height + scale,
        pattern_width,
        scale,
        0,
    );

    // The paper-white split leaves one pixel uncovered when the width is odd.
    if !pattern_width.is_multiple_of(2) {
        canvas.rect(
            pattern_x + pattern_width - 1,
            pattern_y,
            1,
            pattern_height,
            0,
        );
    }

    let ink = if pq {
        signal(values[0] as f32, PAPER_WHITE_REFERENCE_NITS, true)
    } else {
        SDR_INK
    };

    canvas.text(&label(step, values), height / 12, scale, ink);
    canvas.text(instruction(step), height / 5, scale, ink);

    if step == Step::SdrMatch {
        let white = values[0] as f32;

        super::sdr_match::paint(&mut canvas, white, options, height / 4, height * 3 / 4, pq);
    } else {
        // The previous screen may have painted anywhere in the picture band.
        canvas.rect(0, height / 4, width, height / 2, 0);
    }

    for index in 0..RAMP_PATCHES {
        let patch = match step {
            Step::SdrMatch => continue,
            Step::PaperWhite => paper_white_patch(index, pattern_width, values),
            Step::Peak => peak_patch(index, pattern_width, values),
            Step::BlackLevel => black_level_patch(index, pattern_width, values),
        };

        let gray = signal(patch.nits, patch.white_nits, pq);

        canvas.rect(
            pattern_x + patch.left,
            pattern_y,
            patch.right - patch.left,
            pattern_height,
            gray,
        );

        // Underline the patch that matches the currently selected black level.
        let is_selected_black = step == Step::BlackLevel
            && first_black_millinits(values) + index as i32 * BLACK_STEP_MILLINITS == values[2];

        if is_selected_black {
            canvas.rect(
                pattern_x + patch.left,
                pattern_y + pattern_height + scale,
                patch.right - patch.left,
                scale,
                ink,
            );
        }
    }

    if !pq {
        canvas.text("preview, needs HDR output", height * 2 / 3, scale, ink);
    }

    canvas.text(
        "Left/Right adjust   Escape quit",
        height * 4 / 5,
        scale,
        ink,
    );
    canvas.text(continue_hint(step), height * 9 / 10, scale, ink);
}
