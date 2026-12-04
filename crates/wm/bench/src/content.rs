//! Immutable scene textures shared by benchmark clients. Frames select overlapping SHM views.
use std::hash::Hasher;
use std::io::{self, Write};

pub fn seed() -> Result<u32, std::num::ParseIntError> {
    std::env::var("WM_BENCH_SEED")
        .unwrap_or_else(|_| "17".into())
        .parse()
}

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;

    x.wrapping_mul(0x846ca68b) ^ (x >> 16)
}

fn lattice(x: usize, y: usize, seed: u32) -> u32 {
    hash((x as u32).wrapping_mul(73856093) ^ (y as u32).wrapping_mul(19349663) ^ seed)
}

/// Linear interpolation between two 8-bit values; `weight` is in 0..=256.
fn blend(from: u32, to: u32, weight: u32) -> u32 {
    (from * (256 - weight) + to * weight) >> 8
}

/// Smoothstep of `position / scale`, as a 0..=256 weight.
fn smooth(position: usize, scale: usize) -> u32 {
    let fraction = (position * 256 / scale) as u32;
    (fraction * fraction * (768 - 2 * fraction)) >> 16
}

fn photo(row: &mut [[u8; 3]], y: usize, height: usize, seed: u32) {
    let width = row.len();

    for (x, pixel) in row.iter_mut().enumerate() {
        *pixel = [
            (10 + 22 * x / width) as u8,
            25,
            (60 - 40 * y / height) as u8,
        ];
    }

    for (scale, shift) in [(256, 1), (64, 2), (16, 3), (4, 5)] {
        let t = smooth(y % scale, scale);
        let edge = |x| {
            let a = lattice(x, y / scale, seed);
            let b = lattice(x, y / scale + 1, seed);
            [0, 8, 16].map(|s| blend((a >> s) & 255u32, (b >> s) & 255u32, t))
        };

        let mut left = edge(0);

        for (i, chunk) in row.chunks_mut(scale).enumerate() {
            let right = edge(i + 1);

            for (x, pixel) in chunk.iter_mut().enumerate() {
                let t = smooth(x, scale);

                for channel in 0..3 {
                    let texture = blend(left[channel], right[channel], t) >> shift;
                    pixel[channel] = pixel[channel].saturating_add(texture as u8);
                }
            }

            left = right;
        }
    }
}

fn text(row: &mut [[u8; 3]], y: usize, seed: u32, terminal: bool) {
    let line = y / 16;
    let mut bits = lattice(0, line, seed);
    let margin = if terminal { 6 } else { row.len() / 9 };
    let end = row
        .len()
        .saturating_sub(margin + (bits as usize % (row.len() / 4 + 1)));
    let mut x = margin;

    while x < end {
        bits = hash(bits);

        let color = if terminal {
            [
                [195, 205, 213],
                [195, 205, 213],
                [132, 196, 162],
                [224, 176, 112],
            ][bits as usize % 4]
        } else {
            [49, 53, 61]
        };

        for i in 0..2 + (bits % 10) {
            let glyph = hash(bits.wrapping_add(i));
            let width = 3 + glyph as usize % 4;

            if (3..12).contains(&(y % 16)) {
                let mask = hash(glyph % 62 + (y as u32 % 16 / 2) * 64) | 1;

                for dx in 0..width {
                    if x + dx < end && mask & (1 << dx) != 0 {
                        row[x + dx] = color;
                    }
                }
            }

            x += width + 2;
        }

        x += 5;
    }
}

pub fn canonical(kind: &str) -> &str {
    match kind {
        "text" => "terminal",
        "ui" => "browser",
        "photo" => "video",
        other => other,
    }
}

pub fn offsets(kind: &str, animate: bool) -> Vec<usize> {
    if !animate {
        return vec![0];
    }

    match canonical(kind) {
        "terminal" => (0..32).map(|i| i * 16).collect(),
        "browser" => (0..128).map(|i| i * 3).collect(),
        // A coprime step traverses every offset before repeating.
        "video" => (0..127).map(|i| i * 47 % 127).collect(),
        _ => vec![0],
    }
}

/// Pixel layout of the rows `draw` writes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PixelFormat {
    /// Binary PPM payload: three bytes per pixel, red first.
    Ppm,
    /// Four bytes per pixel in XRGB8888 memory order (B, G, R, 255).
    Rgb,
    /// Four bytes of opaque ARGB2101010: a PQ ramp with scene detail in the midtones.
    Pq,
    /// Like `Pq` but one-third opaque with premultiplied color (alpha code 1).
    PqAlpha,
}

impl PixelFormat {
    /// Parse the names callers pass to `draw`: `ppm`, `rgb`, `pq` or `pq-alpha`.
    fn from_name(name: &str) -> io::Result<Self> {
        match name {
            "ppm" => Ok(Self::Ppm),
            "rgb" => Ok(Self::Rgb),
            "pq" => Ok(Self::Pq),
            "pq-alpha" => Ok(Self::PqAlpha),
            _ => Err(io::Error::other(format!("unknown pixel format {name}"))),
        }
    }
}

/// Terminal background and the browser chrome colors.
const TERMINAL_BACKGROUND: [u8; 3] = [28, 32, 39];
const BROWSER_BACKGROUND: [u8; 3] = [247, 246, 242];
const BROWSER_TOOLBAR: [u8; 3] = [216, 222, 230];
const BROWSER_BORDER: [u8; 3] = [94, 99, 107];
const TOOLBAR_HEIGHT: usize = 36;
const TEXT_LINE_HEIGHT: usize = 16;
const BROWSER_PHOTO_TOP: usize = 96;

/// Fill `row` with one scanline of the browser scene.
fn browser_row(row: &mut [[u8; 3]], y: usize, height: usize, seed: u32) {
    let width = row.len();
    row.fill(BROWSER_BACKGROUND);

    if y < TOOLBAR_HEIGHT {
        row.fill(match y {
            15 | 35 => BROWSER_BORDER,
            0..15 => [81 + y as u8, 92 + y as u8, 112 + y as u8],
            _ => BROWSER_TOOLBAR,
        });
        text(row, y, seed, false);
        return;
    }

    if (BROWSER_PHOTO_TOP..BROWSER_PHOTO_TOP + height / 4).contains(&y) {
        photo(&mut row[width / 9..width - width / 9], y, height, seed);
    } else if !(y / TEXT_LINE_HEIGHT).is_multiple_of(6) {
        text(row, y, seed, false);
    }
}

/// Fill `row` with scanline `y` of the scene `kind`.
fn scene_row(
    kind: &str,
    row: &mut [[u8; 3]],
    y: usize,
    height: usize,
    seed: u32,
) -> io::Result<()> {
    match kind {
        "video" | "wallpaper" => photo(row, y, height, seed),
        "terminal" => {
            row.fill(TERMINAL_BACKGROUND);

            if lattice(0, y / TEXT_LINE_HEIGHT, seed) % 5 != 1 {
                text(row, y, seed, true);
            }
        }
        "browser" => browser_row(row, y, height, seed),
        "synthetic-checkerboard" => {
            for (x, pixel) in row.iter_mut().enumerate() {
                let dark = (x / 16 + y / 16).is_multiple_of(2);
                *pixel = if dark { [64; 3] } else { [192; 3] };
            }
        }
        "synthetic-period16" => {
            for (x, pixel) in row.iter_mut().enumerate() {
                let noise = lattice(x, y % 16, seed).to_le_bytes();
                *pixel = [noise[0], noise[1], noise[2]];
            }
        }
        "synthetic-solid" => row.fill([0; 3]),
        _ => {
            return Err(io::Error::other(format!(
                "unknown benchmark content {kind}"
            )));
        }
    }

    Ok(())
}

/// Convert one RGB scanline to XRGB8888 pixels.
fn pack_row(row: &[[u8; 3]], packed: &mut [u8]) {
    let pixels = packed.as_chunks_mut::<4>().0;

    for (&[red, green, blue], pixel) in row.iter().zip(pixels) {
        *pixel = [blue, green, red, 255];
    }
}

/// Convert one RGB scanline to ARGB2101010 pixels on a horizontal PQ ramp.
fn pack_row_pq(row: &[[u8; 3]], packed: &mut [u8], y: usize, seed: u32, translucent: bool) {
    let width = row.len();
    let pixels = packed.as_chunks_mut::<4>().0;

    for (x, (&rgb, pixel)) in row.iter().zip(pixels).enumerate() {
        *pixel = pq_pixel(rgb, x, y, width, seed, translucent);
    }
}

/// One ARGB2101010 pixel: the PQ ramp keeps both ends of the range and adds texture in between.
fn pq_pixel(
    rgb: [u8; 3],
    x: usize,
    y: usize,
    width: usize,
    seed: u32,
    translucent: bool,
) -> [u8; 4] {
    let ramp = (1023 * x / (width - 1).max(1)) as i32;
    let amplitude = ramp.min(1023 - ramp);
    let dither = (lattice(x, y, seed) & 3) as i32;
    let [red, green, blue] = rgb.map(|channel| {
        let detail = (i32::from(channel) - 128) * amplitude / 256;
        (ramp + detail + dither).clamp(0, 1023) as u32
    });

    let word = if translucent {
        // ARGB2101010 alpha code 1 means one-third opacity; premultiply RGB.
        (1 << 30) | ((red / 3) << 20) | ((green / 3) << 10) | (blue / 3)
    } else {
        red << 20 | green << 10 | blue
    };

    word.to_le_bytes()
}

/// Write `width` x `height` pixels of the scene `kind` in `format` and log its hash to stderr.
pub fn draw(
    mut out: impl Write,
    kind: &str,
    width: usize,
    height: usize,
    seed: u32,
    format: &str,
) -> io::Result<()> {
    let format = PixelFormat::from_name(format)?;
    let kind = canonical(kind);
    let mut row = vec![[0u8; 3]; width];
    let mut digest = std::collections::hash_map::DefaultHasher::new();
    let mut packed = vec![0; width * 4];

    for y in 0..height {
        // Solid black XRGB rows are already all zero in `packed`.
        if kind == "synthetic-solid" && format == PixelFormat::Rgb {
            digest.write(&packed);
            out.write_all(&packed)?;
            continue;
        }

        scene_row(kind, &mut row, y, height, seed)?;

        if format == PixelFormat::Ppm {
            digest.write(row.as_flattened());
            out.write_all(row.as_flattened())?;
            continue;
        }

        match format {
            PixelFormat::Pq => pack_row_pq(&row, &mut packed, y, seed, false),
            PixelFormat::PqAlpha => pack_row_pq(&row, &mut packed, y, seed, true),
            _ => pack_row(&row, &mut packed),
        }

        digest.write(&packed);
        out.write_all(&packed)?;
    }

    eprintln!(
        "content {kind} {width}x{height} seed={seed} hash={:016x}",
        digest.finish()
    );
    Ok(())
}
