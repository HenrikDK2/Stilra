//! Immutable scene textures shared by benchmark clients. Frames select overlapping SHM views.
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

fn blend(a: u32, b: u32, t: u32) -> u32 {
    (a * (256 - t) + b * t) >> 8
}

fn smooth(t: usize, scale: usize) -> u32 {
    let v = (t * 256 / scale) as u32;
    (v * v * (768 - 2 * v)) >> 16
}

fn photo(row: &mut [[u8; 3]], y: usize, height: usize, seed: u32) {
    let width = row.len();
    for (x, p) in row.iter_mut().enumerate() {
        *p = [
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
                for c in 0..3 {
                    pixel[c] =
                        pixel[c].saturating_add((blend(left[c], right[c], t) >> shift) as u8);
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
        k => k,
    }
}

pub fn offsets(kind: &str, animate: bool) -> Vec<usize> {
    if !animate {
        return vec![0];
    }
    match canonical(kind) {
        "terminal" => (0..32).map(|i| i * 16).collect(),
        "browser" => (0..128).map(|i| i * 3).collect(),
        "video" => (0..127).map(|i| i * 47 % 127).collect(),
        _ => vec![0],
    }
}

pub fn draw(
    mut out: impl Write,
    kind: &str,
    w: usize,
    h: usize,
    seed: u32,
    format: &str,
) -> io::Result<()> {
    let kind = canonical(kind);
    let mut row = vec![[0u8; 3]; w];
    let mut digest = std::collections::hash_map::DefaultHasher::new();
    use std::hash::Hasher;
    let mut packed = vec![0; w * 4];
    for y in 0..h {
        match kind {
            "video" | "wallpaper" => photo(&mut row, y, h, seed),
            "terminal" => {
                row.fill([28, 32, 39]);
                if lattice(0, y / 16, seed) % 5 != 1 {
                    text(&mut row, y, seed, true);
                }
            }
            "browser" => {
                row.fill([247, 246, 242]);
                if y < 36 {
                    row.fill(match y {
                        15 | 35 => [94, 99, 107],
                        0..15 => [81 + y as u8, 92 + y as u8, 112 + y as u8],
                        _ => [216, 222, 230],
                    });
                    text(&mut row, y, seed, false);
                } else if (96..96 + h / 4).contains(&y) {
                    photo(&mut row[w / 9..w - w / 9], y, h, seed);
                } else if y / 16 % 6 != 0 {
                    text(&mut row, y, seed, false);
                }
            }
            "synthetic-checkerboard" => {
                for (x, p) in row.iter_mut().enumerate() {
                    *p = if (x / 16 + y / 16).is_multiple_of(2) {
                        [64; 3]
                    } else {
                        [192; 3]
                    };
                }
            }
            "synthetic-period16" => {
                for (x, p) in row.iter_mut().enumerate() {
                    *p = lattice(x, y % 16, seed).to_le_bytes()[..3]
                        .try_into()
                        .unwrap();
                }
            }
            "synthetic-solid" => row.fill([0; 3]),
            _ => {
                return Err(io::Error::other(format!(
                    "unknown benchmark content {kind}"
                )));
            }
        }
        if format == "ppm" {
            digest.write(row.as_flattened());
            out.write_all(row.as_flattened())?;
            continue;
        }
        for (x, ([r, g, b], p)) in row
            .iter()
            .copied()
            .zip(packed.as_chunks_mut::<4>().0.iter_mut())
            .enumerate()
        {
            if matches!(format, "pq" | "pq-alpha") {
                let ramp = (1023 * x / (w - 1).max(1)) as i32;
                let code = |v: u8| {
                    (ramp
                        + (i32::from(v) - 128) * ramp.min(1023 - ramp) / 256
                        + (lattice(x, y, seed) & 3) as i32)
                        .clamp(0, 1023) as u32
                };
                let word = if format == "pq-alpha" {
                    (1 << 30) | ((code(r) / 3) << 20) | ((code(g) / 3) << 10) | (code(b) / 3)
                } else {
                    code(r) << 20 | code(g) << 10 | code(b)
                };
                p.copy_from_slice(&word.to_le_bytes());
            } else {
                p.copy_from_slice(&[b, g, r, 255]);
            }
        }
        digest.write(&packed);
        out.write_all(&packed)?;
    }
    eprintln!(
        "content {kind} {w}x{h} seed={seed} hash={:016x}",
        digest.finish()
    );
    Ok(())
}
