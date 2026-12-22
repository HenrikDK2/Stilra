//! Wallpaper placement: solid fill, unscaled center/tile, and filtered scaling.

mod raster;

use crate::{Error, Image, dimensions};
use raster::{Axis, Raster, Sample, TapTable, Taps};

const OPAQUE: u32 = 0xff00_0000;

/// Above this source or destination width, every pixel is computed directly
/// instead of with the separable tap table.
const SEPARABLE_MAX_WIDTH: usize = 65536;
/// Scaled outputs at least this large are painted by several threads.
const PARALLEL_MIN_PIXELS: usize = 1024 * 1024;
/// Most threads used to paint one scaled output.
const MAX_WORKERS: usize = 8;

/// How the wallpaper image is placed on the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Scale to cover the output, cropping the overflow evenly.
    Fill,
    /// Scale to fit inside the output, leaving background bars.
    Fit,
    /// Scale each axis independently to the output size.
    Stretch,
    /// Unscaled, centered and cropped to the output.
    Center,
    /// Unscaled, repeated from the top-left corner.
    Tile,
    /// Background color only; no image.
    Solid,
}

impl Mode {
    /// Parse the wallpaper configuration or command-line mode.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "fill" => Some(Self::Fill),
            "fit" => Some(Self::Fit),
            "stretch" => Some(Self::Stretch),
            "center" => Some(Self::Center),
            "tile" => Some(Self::Tile),
            "solid" | "solid_color" => Some(Self::Solid),
            _ => None,
        }
    }
}

/// Blends a straight-alpha pixel over an opaque background color.
#[inline]
fn composite(pixel: u32, background: u32) -> u32 {
    let alpha = pixel >> 24;

    if alpha == 255 {
        return pixel;
    }

    let blend = |shift: u32| {
        let foreground = (pixel >> shift & 255) * alpha;
        let behind = (background >> shift & 255) * (255 - alpha);
        ((foreground + behind + 127) / 255) << shift
    };

    OPAQUE | blend(16) | blend(8) | blend(0)
}

/// Destination raster: `width * height` opaque pixels, row-major.
struct Canvas {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    background: u32,
}

/// Renders `image` into a `w` by `h` raster according to `mode`, over `color`.
pub fn render(
    image: Option<&Image>,
    w: usize,
    h: usize,
    mode: Mode,
    color: u32,
) -> Result<Vec<u32>, Error> {
    render_with_workers(image, w, h, mode, color, usize::MAX)
}

/// Source origin when the canvas is covered by one unscaled crop.
fn crop_origin(image: &Image, width: usize, height: usize, mode: Mode) -> Option<(usize, usize)> {
    let extra_x = image.width.checked_sub(width)?;
    let extra_y = image.height.checked_sub(height)?;

    match mode {
        Mode::Solid => None,
        Mode::Tile => Some((0, 0)),
        Mode::Center => Some((extra_x / 2, extra_y / 2)),
        // Fill has unit scale only when one axis matches. A half-pixel
        // origin still needs the box filter to blend adjacent pixels.
        Mode::Fill if extra_x == 0 && extra_y.is_multiple_of(2) => Some((0, extra_y / 2)),
        Mode::Fill if extra_y == 0 && extra_x.is_multiple_of(2) => Some((extra_x / 2, 0)),
        Mode::Fit | Mode::Stretch if extra_x == 0 && extra_y == 0 => Some((0, 0)),
        _ => None,
    }
}

#[cfg(feature = "slideshow")]
pub(crate) fn render_owned(
    mut image: Image,
    width: usize,
    height: usize,
    mode: Mode,
    color: u32,
) -> Result<Vec<u32>, Error> {
    let Some((left, top)) = crop_origin(&image, width, height, mode) else {
        return render(Some(&image), width, height, mode, color);
    };

    let count = dimensions(width, height)?;
    if dimensions(image.width, image.height)? != image.pixels.len() {
        return Err("invalid source raster");
    }

    if (image.width, image.height) == (width, height) {
        for pixel in &mut image.pixels {
            *pixel = composite(*pixel, color);
        }
    } else {
        // Destination indices never exceed their source, even in overlapping rows.
        for y in 0..height {
            let start = (top + y) * image.width + left;
            for x in 0..width {
                image.pixels[y * width + x] = composite(image.pixels[start + x], color);
            }
        }
        image.pixels.truncate(count);
        image.pixels.shrink_to_fit();
    }

    Ok(image.pixels)
}

/// Render with a cap on total workers, including the calling thread.
/// A cap of one (or zero) keeps all scaling on the calling thread.
pub fn render_with_workers(
    image: Option<&Image>,
    w: usize,
    h: usize,
    mode: Mode,
    color: u32,
    workers: usize,
) -> Result<Vec<u32>, Error> {
    let pixel_count = dimensions(w, h)?;

    if mode == Mode::Solid {
        return Ok(vec![color | OPAQUE; pixel_count]);
    }

    let source = image.ok_or("missing source image")?;

    if dimensions(source.width, source.height)? != source.pixels.len() {
        return Err("invalid source raster");
    }

    if let Some((left, top)) = crop_origin(source, w, h, mode) {
        let rows = source.pixels.chunks_exact(source.width.max(1));
        let mut pixels = Vec::with_capacity(pixel_count);

        for row in rows.skip(top).take(h) {
            pixels.extend(
                row[left..][..w]
                    .iter()
                    .map(|&pixel| composite(pixel, color)),
            );
        }

        return Ok(pixels);
    }

    let pixels = match mode {
        Mode::Fill | Mode::Stretch => vec![0; pixel_count],
        _ => vec![color | OPAQUE; pixel_count],
    };

    let mut canvas = Canvas {
        pixels,
        width: w,
        height: h,
        background: color,
    };

    match mode {
        Mode::Center => place_unscaled(&mut canvas, source, Placement::Center),
        Mode::Tile => place_unscaled(&mut canvas, source, Placement::Tile),
        _ => place_scaled(&mut canvas, source, mode, workers.max(1)),
    }

    Ok(canvas.pixels)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// One copy in the middle, cropped to the canvas.
    Center,
    /// Repeated from the top-left corner.
    Tile,
}

/// Copies source pixels one to one, composited over the background.
fn place_unscaled(canvas: &mut Canvas, source: &Image, placement: Placement) {
    let (source_width, source_height) = (source.width, source.height);
    let (width, height) = (canvas.width, canvas.height);

    let (covered_width, covered_height) = match placement {
        Placement::Center => (width.min(source_width), height.min(source_height)),
        Placement::Tile => (width, height),
    };

    let left = (width - covered_width) / 2;
    let top = (height - covered_height) / 2;

    for y in 0..covered_height {
        let source_y = match placement {
            Placement::Center => y + (source_height - covered_height) / 2,
            Placement::Tile => y % source_height,
        };

        let row = &mut canvas.pixels[(y + top) * width + left..][..covered_width];

        for (x, pixel) in row.iter_mut().enumerate() {
            let source_x = match placement {
                Placement::Center => x + (source_width - covered_width) / 2,
                Placement::Tile => x % source_width,
            };

            *pixel = composite(
                source.pixels[source_y * source_width + source_x],
                canvas.background,
            );
        }
    }
}

/// Resamples the source to cover (`Fill`), fit inside (`Fit`) or exactly
/// match (`Stretch`) the canvas.
fn place_scaled(canvas: &mut Canvas, source: &Image, mode: Mode, workers: usize) {
    let (width, height) = (canvas.width, canvas.height);
    let x_ratio = source.width as f64 / width as f64;
    let y_ratio = source.height as f64 / height as f64;

    // Fit keeps the aspect ratio and leaves background bars around the image.
    let (scaled_width, scaled_height) = if mode == Mode::Fit {
        let ratio = x_ratio.max(y_ratio);
        (
            ((source.width as f64 / ratio).round() as usize).clamp(1, width),
            ((source.height as f64 / ratio).round() as usize).clamp(1, height),
        )
    } else {
        (width, height)
    };

    // Fill uses one ratio on both axes and centers the crop.
    let axis = |input: usize, output: usize| {
        let ratio = if mode == Mode::Fill {
            x_ratio.min(y_ratio)
        } else {
            input as f64 / output as f64
        };
        Axis {
            input,
            ratio,
            offset: (input as f64 - output as f64 * ratio) * 0.5,
        }
    };

    let raster = Raster {
        source,
        background: canvas.background,
        x_axis: axis(source.width, scaled_width),
        y_axis: axis(source.height, scaled_height),
        stride: width,
        scaled_width,
    };

    let top = (height - scaled_height) / 2;
    let band = &mut canvas.pixels[top * width..(top + scaled_height) * width];

    if scaled_width > SEPARABLE_MAX_WIDTH || source.width > SEPARABLE_MAX_WIDTH {
        raster.paint_exact(band);
    } else {
        paint_separable(&raster, band, scaled_height, workers);
    }
}

/// Threads used to paint `pixels` scaled pixels.
fn worker_count(pixels: usize, limit: usize) -> usize {
    if limit > 1 && pixels >= PARALLEL_MIN_PIXELS {
        std::thread::available_parallelism()
            .map_or(1, |count| count.get().min(MAX_WORKERS).min(limit))
    } else {
        1
    }
}

/// Paints `rows` scaled rows into `band`, splitting them across worker threads.
fn paint_separable(raster: &Raster<'_>, band: &mut [u32], rows: usize, limit: usize) {
    let width = raster.scaled_width;
    let stride = raster.stride;
    let taps = Taps::new(TapTable::new(&raster.x_axis, width));

    let workers = worker_count(width * rows, limit);
    let exact_pairs = raster.exact_pairs();
    // The exact pair path keeps its own integer rows.
    let scratch_per_part = if exact_pairs { 1 } else { taps.scratch(width) };
    let paint = |part: &mut [u32], first_y, scratch: &mut [Sample]| {
        if exact_pairs {
            raster.rows_exact_pairs(part, first_y, taps.columns());
        } else {
            raster.rows_blended(part, first_y, &taps, scratch);
        }
    };

    if workers == 1 {
        paint(band, 0, &mut vec![[0.; 4]; scratch_per_part]);
        return;
    }

    let rows_per_part = rows.div_ceil(workers);
    let part_count = rows.div_ceil(rows_per_part);

    let mut scratch = vec![[0.; 4]; part_count * scratch_per_part];
    let mut parts = band
        .chunks_mut(rows_per_part * stride)
        .zip(scratch.chunks_exact_mut(scratch_per_part));
    let (first, first_scratch) = parts.next().expect("at least one part");

    let complete = std::thread::scope(|scope| {
        for (index, (part, scratch)) in parts.enumerate() {
            let first_y = (index + 1) * rows_per_part;
            let work = Box::new(move || paint(part, first_y, scratch));

            if crate::spawn_worker(scope, work).is_err() {
                return false;
            }
        }

        paint(first, 0, first_scratch);
        true
    });

    // Thread creation failed: paint everything on this thread.
    if !complete {
        paint(band, 0, &mut scratch[..scratch_per_part]);
    }
}
