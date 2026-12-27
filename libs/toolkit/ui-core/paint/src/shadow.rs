//! Retained soft shadow around a rounded rectangle.

use crate::{Painter, Rect, Rgba};
use stilra_raster::{Color, FillRule, Mask, Path};

/// Shape and blur the cached coverage was built for, in buffer pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Geometry {
    width: i32,
    height: i32,
    radius: i32,
    blur: i32,
    margin: i32,
    offset: (i32, i32),
}

/// Gaussian shadow of a rounded rectangle, drawn only outside the shape so a
/// translucent fill on top never darkens. Coverage is rebuilt only when size,
/// scale or settings change; keep one per shadowed surface.
///
/// ```
/// use stilra_ui_core_paint::{BoxShadow, Painter, Rect, Rgba, Shapes};
///
/// let mut shadow = BoxShadow::new(20).blur(25).offset(0, 18).margin(12);
/// let mut shapes = Shapes::default();
/// let mut pixels = vec![0; 120 * 240];
/// let mut painter = Painter::new(&mut pixels, (120, 240), 1, &mut shapes);
/// shadow.draw(&mut painter, Rect::new(12, 12, 96, 200), Rgba::new(0, 0, 0, 0x73));
/// ```
pub struct BoxShadow {
    radius: i32,
    blur: i32,
    margin: i32,
    offset: (i32, i32),
    built: Option<Geometry>,
    blurred: stilra_raster::Shadow,
    outside: Mask,
}

impl BoxShadow {
    /// Shadow of a rectangle with corner `radius`; blur 12, no offset, no margin.
    pub fn new(radius: i32) -> Self {
        Self {
            radius,
            blur: 12,
            margin: 0,
            offset: (0, 0),
            built: None,
            blurred: stilra_raster::Shadow::default(),
            outside: Mask::default(),
        }
    }

    /// Gaussian sigma in logical pixels.
    pub fn blur(self, sigma: i32) -> Self {
        Self {
            blur: sigma.max(1),
            ..self
        }
    }

    /// Shadow displacement from the shape in logical pixels.
    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            offset: (dx, dy),
            ..self
        }
    }

    /// Room drawn around the shape; zero keeps the shadow inside its bounds
    /// (visible in the rounded corners only).
    pub fn margin(self, margin: i32) -> Self {
        Self {
            margin: margin.max(0),
            ..self
        }
    }

    /// Draws the shadow of the rounded `rect` tinted with straight RGBA `rgba`.
    pub fn draw(&mut self, painter: &mut Painter<'_>, rect: Rect, rgba: Rgba) {
        if rgba.alpha == 0 || rect.is_empty() {
            return;
        }

        let scale = painter.scale();
        let body = rect.scaled(scale);
        let geometry = Geometry {
            width: body.width,
            height: body.height,
            radius: scale.physical(self.radius),
            blur: scale.physical(self.blur),
            margin: scale.physical(self.margin),
            offset: (scale.physical(self.offset.0), scale.physical(self.offset.1)),
        };

        if self.built != Some(geometry) {
            self.build(geometry);
            self.built = Some(geometry);
        }

        let origin = body.inset(-geometry.margin);

        painter
            .canvas
            .composite(&self.outside, origin.x, origin.y, Color::from(rgba));
    }

    fn build(&mut self, shape: Geometry) {
        let padding = 3 * shape.blur;
        let radius = [shape.radius as f32; 4];
        let mut outline = Path::new();

        outline.rounded_rect(
            padding as f32,
            padding as f32,
            shape.width as f32,
            shape.height as f32,
            radius,
        );

        let blurred = self.blurred.get(
            (shape.width + 2 * padding) as usize,
            (shape.height + 2 * padding) as usize,
            &outline,
            shape.blur as f32,
        );

        outline.clear();
        outline.rounded_rect(
            shape.margin as f32,
            shape.margin as f32,
            shape.width as f32,
            shape.height as f32,
            radius,
        );

        let width = (shape.width + 2 * shape.margin) as usize;
        let height = (shape.height + 2 * shape.margin) as usize;

        self.outside = Mask::new(width, height);
        self.outside.fill(&outline, FillRule::NonZero);
        self.outside.release_scratch();

        // Shadow pixel (x, y) of the output reads the blurred shape displaced by
        // the offset; coverage inside the shape is cut out.
        let shift_x = padding - shape.margin - shape.offset.0;
        let shift_y = padding - shape.margin - shape.offset.1;

        for (row, pixels) in self.outside.pixels.chunks_exact_mut(width).enumerate() {
            let source_y = row as i32 + shift_y;

            for (column, pixel) in pixels.iter_mut().enumerate() {
                let source_x = column as i32 + shift_x;
                let inside = (0..blurred.width as i32).contains(&source_x)
                    && (0..blurred.height as i32).contains(&source_y);

                let shadow = if inside {
                    blurred.pixels[source_y as usize * blurred.width + source_x as usize]
                } else {
                    0
                };

                *pixel = ((u16::from(255 - *pixel) * u16::from(shadow) + 127) / 255) as u8;
            }
        }
    }
}

#[test]
fn fractional_shadow_never_tints_the_cutout() {
    let scale = crate::Scale::from_units(150);
    let mut shadow = BoxShadow::new(0).blur(2).margin(3);
    let mut shapes = crate::Shapes::default();
    for phase in 0..4 {
        let rect = Rect::new(5 + phase, 5 + phase, 13, 13);
        let mut pixels = [0; 40 * 40];
        shadow.draw(
            &mut Painter::new(&mut pixels, (32, 32), scale, &mut shapes),
            rect,
            Rgba::opaque(0, 0, 0),
        );
        let body = rect.scaled(scale);
        assert!(pixels.iter().any(|&pixel| pixel != 0));
        for y in body.y..body.bottom() {
            for x in body.x..body.right() {
                assert_eq!(pixels[(y * 40 + x) as usize], 0);
            }
        }
    }
}
