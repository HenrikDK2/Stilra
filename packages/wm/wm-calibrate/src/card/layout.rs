//! Test-card geometry and pixel codes, shared by the painter and `--dump-layout`.
//!
//! Every value is a gamma-encoded XRGB8888 code written straight into an untagged
//! surface, so the desktop treats it as SDR content in SDR and in HDR mode.

/// PLUGE bars: codes 0 through 24.
pub const PLUGE_BARS: usize = 25;
/// Near-white bars: codes 235 through 255.
pub const WHITE_FIRST: u32 = 235;
pub const WHITE_BARS: usize = 21;
/// Solid patches beside each line pattern, numbered 1 through 9; patch 5 is gamma 2.2.
pub const PATCHES: usize = 9;
/// Code distance between neighbouring solid patches.
const PATCH_STEP: i32 = 6;
pub const RAMP_STEPS: usize = 32;
pub const GRADIENT_STEPS: usize = 256;

/// One line pattern: a single white row (code 255) in every `period` rows, the rest
/// black (code 0).
///
/// Maths: with black at 0 the pattern's average light is `Y_white / period`, whatever
/// the panel's tone curve. A solid patch of code `c` emits `Y_white * (c / 255)^gamma`.
/// They match at `c = 255 * period^(-1 / gamma)`; for gamma 2.2 and periods 2, 4, 8
/// (50 %, 25 %, 12.5 %) that is 186.1, 135.8 and 99.1. The patches are centred on the
/// rounded value; the number of the one that matches shows the real response.
pub struct Level {
    pub name: &'static str,
    pub period: usize,
}

pub const LEVELS: [Level; 3] = [
    Level {
        name: "50%",
        period: 2,
    },
    Level {
        name: "25%",
        period: 4,
    },
    Level {
        name: "12.5%",
        period: 8,
    },
];

impl Level {
    /// Code of the solid patch that matches the pattern on a gamma 2.2 panel.
    pub fn center(&self) -> i32 {
        (255. * (self.period as f32).powf(-1. / 2.2)).round() as i32
    }

    /// Code of patch `number` (1 through 9).
    pub fn patch_code(&self, number: usize) -> u8 {
        (self.center() + PATCH_STEP * (number as i32 - 5)).clamp(0, 255) as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Solid(u32),
    /// Rows alternate: one white row, then `period - 1` black rows, from the top.
    Lines {
        period: usize,
    },
}

pub struct Region {
    pub name: String,
    pub rect: Rect,
    pub fill: Fill,
}

/// A label drawn under a bar or patch.
pub struct Label {
    pub text: String,
    pub x: usize,
    pub y: usize,
    pub scale: usize,
}

pub struct Layout {
    pub regions: Vec<Region>,
    pub labels: Vec<Label>,
    pub text_scale: usize,
}

pub fn gray(code: u32) -> u32 {
    code * 0x01_0101
}

/// Saturation ramps: name, start gray, end color.
pub const RAMPS: [(&str, [u8; 3], [u8; 3]); 4] = [
    ("red", [128; 3], [255, 0, 0]),
    ("green", [128; 3], [0, 255, 0]),
    ("blue", [128; 3], [0, 0, 255]),
    ("skin", [170; 3], [222, 171, 140]),
];

/// Ramp step `step` as XRGB: a gray mixed towards the primary or skin tone.
pub fn ramp_color(from: [u8; 3], to: [u8; 3], step: usize) -> u32 {
    let last = RAMP_STEPS as i32 - 1;
    let mix = |index: usize| {
        let (a, b) = (i32::from(from[index]), i32::from(to[index]));

        (a + ((b - a) * step as i32 + last / 2).div_euclid(last)) as u32
    };

    mix(0) << 16 | mix(1) << 8 | mix(2)
}

impl Layout {
    pub fn new(width: usize, height: usize) -> Self {
        let margin = width / 16;
        let inner = width - 2 * margin;
        let mut layout = Self {
            regions: Vec::new(),
            labels: Vec::new(),
            text_scale: (width / 640).clamp(1, 3),
        };

        let band = |fraction: f32| (height as f32 * fraction) as usize;

        layout.bars(margin, inner, band(0.18), band(0.10));
        layout.gamma(margin, inner, band(0.34), band(0.066), band(0.095));
        layout.ramps(margin, inner, band(0.65), band(0.03), band(0.036));
        layout.gradient(margin, inner, band(0.82), band(0.06));

        layout
    }

    fn solid(&mut self, name: String, rect: Rect, color: u32) {
        self.regions.push(Region {
            name,
            rect,
            fill: Fill::Solid(color),
        });
    }

    /// Centres `text` under a slot, as large as fits (up to the card's text scale).
    fn label(&mut self, text: String, slot: usize, x: usize, y: usize) {
        let glyphs = text.len() * 6 - 1;
        let scale = (slot / glyphs).min(self.text_scale);

        if scale > 0 {
            let x = x + (slot - glyphs * scale) / 2;

            self.labels.push(Label { text, x, y, scale });
        }
    }

    fn bars(&mut self, margin: usize, inner: usize, top: usize, height: usize) {
        let half = (inner - inner / 20) / 2;
        let slot = half / PLUGE_BARS;
        let gap = (slot / 6).max(2).min(slot.saturating_sub(1));

        for index in 0..PLUGE_BARS {
            let x = margin + index * slot;
            let rect = Rect {
                x,
                y: top,
                width: slot - gap,
                height,
            };

            self.solid(format!("pluge{index}"), rect, gray(index as u32));
            self.label(format!("{index:02}"), slot, x, top + height + 4);
        }

        let slot = half / WHITE_BARS;
        let start = margin + inner - half;

        for index in 0..WHITE_BARS {
            let code = WHITE_FIRST + index as u32;
            let x = start + index * slot;
            let rect = Rect {
                x,
                y: top,
                width: slot,
                height,
            };

            self.solid(format!("white{code}"), rect, gray(code));
            self.label(format!("{code}"), slot, x, top + height + 4);
        }
    }

    fn gamma(&mut self, margin: usize, inner: usize, top: usize, height: usize, pitch: usize) {
        let pattern = inner * 3 / 20;
        let slot = inner * 16 / 20 / PATCHES;

        for (row, level) in LEVELS.iter().enumerate() {
            let y = top + row * pitch;
            let rect = Rect {
                x: margin + inner / 20,
                y,
                width: pattern,
                height,
            };

            self.regions.push(Region {
                name: format!("lines{}", level.name),
                rect,
                fill: Fill::Lines {
                    period: level.period,
                },
            });

            for number in 1..=PATCHES {
                let x = rect.x + pattern + (number - 1) * slot;
                let rect = Rect {
                    x,
                    y,
                    width: slot,
                    height,
                };

                let code = u32::from(level.patch_code(number));

                self.solid(format!("patch{}:{number}", level.name), rect, gray(code));
                self.label(number.to_string(), slot, x, y + height + 3);
            }
        }
    }

    fn ramps(&mut self, margin: usize, inner: usize, top: usize, height: usize, pitch: usize) {
        let slot = inner / RAMP_STEPS;
        let left = margin + (inner - slot * RAMP_STEPS) / 2;

        for (row, (name, from, to)) in RAMPS.iter().enumerate() {
            for step in 0..RAMP_STEPS {
                let rect = Rect {
                    x: left + step * slot,
                    y: top + row * pitch,
                    width: slot,
                    height,
                };

                self.solid(
                    format!("ramp-{name}:{step}"),
                    rect,
                    ramp_color(*from, *to, step),
                );
            }
        }
    }

    /// 256 equal steps of at least one pixel each, centred.
    fn gradient(&mut self, margin: usize, inner: usize, top: usize, height: usize) {
        let slot = (inner / GRADIENT_STEPS).max(1);
        let left = margin + inner.saturating_sub(slot * GRADIENT_STEPS) / 2;

        for step in 0..GRADIENT_STEPS {
            let rect = Rect {
                x: left + step * slot,
                y: top,
                width: slot,
                height,
            };

            self.solid(format!("grad{step}"), rect, gray(step as u32));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_are_centred_on_gamma_2_2() {
        let centers: Vec<_> = LEVELS.iter().map(Level::center).collect();

        assert_eq!(centers, [186, 136, 99]);
        assert_eq!(LEVELS[0].patch_code(1), 162);
        assert_eq!(LEVELS[2].patch_code(9), 123);
    }

    #[test]
    fn ramps_start_gray_and_end_on_the_target() {
        for (_, from, to) in RAMPS {
            let code = |color: [u8; 3]| {
                u32::from(color[0]) << 16 | u32::from(color[1]) << 8 | u32::from(color[2])
            };

            assert_eq!(ramp_color(from, to, 0), code(from));
            assert_eq!(ramp_color(from, to, RAMP_STEPS - 1), code(to));
        }
    }

    #[test]
    fn regions_stay_inside_the_frame() {
        for (width, height) in [(640, 480), (1280, 800), (1920, 1080), (3440, 1440)] {
            let layout = Layout::new(width, height);

            for region in &layout.regions {
                let rect = region.rect;

                assert!(rect.x + rect.width <= width, "{}", region.name);
                assert!(rect.y + rect.height <= height, "{}", region.name);
            }
        }
    }

    #[test]
    fn gradient_steps_have_equal_width() {
        let layout = Layout::new(1920, 1080);
        let widths: Vec<_> = layout
            .regions
            .iter()
            .filter(|region| region.name.starts_with("grad"))
            .map(|region| region.rect.width)
            .collect();

        assert_eq!(widths.len(), 256);
        assert!(
            widths
                .iter()
                .all(|width| *width == widths[0] && *width >= 1)
        );
    }
}
