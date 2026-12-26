//! Hand-written PNG writer and spec-pixel expectations for generated test corpora.

use png::{BitDepth, ColorType, Encoder};

/// Sample value in `0..=max`, deterministic per position and channel.
pub fn value(col: usize, row: usize, chan: usize, max: u32) -> u32 {
    let mixed = (col * 31 + row * 17 + chan * 53 + (col ^ row) * 7) as u32;
    (mixed.wrapping_mul(2654435761) >> 7) % (max + 1)
}

/// Packs one row of `samples` (each `depth` bits) MSB first.
pub fn pack_row(samples: &[u32], depth: usize) -> Vec<u8> {
    let mut row = vec![0u8; (samples.len() * depth).div_ceil(8)];

    for (i, &s) in samples.iter().enumerate() {
        match depth {
            16 => row[i * 2..i * 2 + 2].copy_from_slice(&(s as u16).to_be_bytes()),
            8 => row[i] = s as u8,
            _ => row[i * depth / 8] |= (s as u8) << (8 - depth - i * depth % 8),
        }
    }

    row
}

pub fn channels(color: ColorType) -> usize {
    match color {
        ColorType::Grayscale | ColorType::Indexed => 1,
        ColorType::GrayscaleAlpha => 2,
        ColorType::Rgb => 3,
        ColorType::Rgba => 4,
    }
}

pub const PALETTE: [[u8; 3]; 16] = {
    let mut p = [[0; 3]; 16];
    let mut i = 0;

    while i < 16 {
        p[i] = [(i * 16) as u8, (255 - i * 9) as u8, (i * i) as u8];
        i += 1;
    }

    p
};

/// Expected 0xAARRGGBB from raw samples, following the PNG spec rules decoders apply.
pub fn expected(
    color: ColorType,
    depth: usize,
    samples: &[u32],
    key: Option<&[u32]>,
    trns: &[u8],
) -> u32 {
    let s = samples;
    let byte = |v: u32| {
        if depth == 16 {
            v >> 8
        } else {
            v * 255 / ((1 << depth) - 1)
        }
    };

    let argb = |a: u32, r: u32, g: u32, b: u32| a << 24 | r << 16 | g << 8 | b;

    match color {
        ColorType::Grayscale => {
            let a = if key.is_some_and(|k| k[0] == s[0]) {
                0
            } else {
                255
            };
            argb(a, byte(s[0]), byte(s[0]), byte(s[0]))
        }
        ColorType::GrayscaleAlpha => argb(byte(s[1]), byte(s[0]), byte(s[0]), byte(s[0])),
        ColorType::Rgb => {
            let a = if key.is_some_and(|k| k == s) { 0 } else { 255 };
            argb(a, byte(s[0]), byte(s[1]), byte(s[2]))
        }
        ColorType::Rgba => argb(byte(s[3]), byte(s[0]), byte(s[1]), byte(s[2])),
        ColorType::Indexed => {
            let p = PALETTE[s[0] as usize];
            let a = trns.get(s[0] as usize).copied().unwrap_or(255);
            argb(
                u32::from(a),
                u32::from(p[0]),
                u32::from(p[1]),
                u32::from(p[2]),
            )
        }
    }
}

pub fn depth_of(bits: usize) -> BitDepth {
    match bits {
        1 => BitDepth::One,
        2 => BitDepth::Two,
        4 => BitDepth::Four,
        8 => BitDepth::Eight,
        _ => BitDepth::Sixteen,
    }
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;

    for &b in bytes {
        crc ^= u32::from(b);

        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xedb8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }

    !crc
}

pub fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

/// Zlib stream of stored blocks.
pub fn stored(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();

    if chunks.peek().is_none() {
        out.extend([1, 0, 0, 0xff, 0xff]);
    }

    while let Some(piece) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        out.extend((piece.len() as u16).to_le_bytes());
        out.extend((!(piece.len() as u16)).to_le_bytes());
        out.extend(piece);
    }

    let (mut a, mut b) = (1u32, 0u32);

    for &byte in raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }

    out.extend((b << 16 | a).to_be_bytes());

    out
}

pub struct Source {
    pub color: ColorType,
    pub depth: usize,
    pub size: (usize, usize),
    /// Samples per pixel, row-major.
    pub samples: Vec<Vec<u32>>,
    pub trns: Vec<u8>,
    pub key: Option<Vec<u32>>,
}

impl Source {
    pub fn new(color: ColorType, depth: usize, size: (usize, usize), with_trns: bool) -> Self {
        let max = (1u32 << depth) - 1;
        let n = channels(color);

        let limit = if color == ColorType::Indexed {
            (1 << depth.min(4)) - 1
        } else {
            max
        };
        let samples = (0..size.0 * size.1)
            .map(|i| {
                (0..n)
                    .map(|c| value(i % size.0, i / size.0, c, limit))
                    .collect()
            })
            .collect();
        let mut trns = Vec::new();
        let mut key = None;

        if with_trns {
            match color {
                ColorType::Indexed => trns = (0..=limit).map(|i| (i * 40 % 256) as u8).collect(),
                ColorType::Grayscale => key = Some(vec![value(0, 0, 0, max)]),
                ColorType::Rgb => key = Some((0..3).map(|c| value(0, 0, c, max)).collect()),
                _ => {}
            }
        }

        Self {
            color,
            depth,
            size,
            samples,
            trns,
            key,
        }
    }

    pub fn row(&self, y: usize, xs: impl Iterator<Item = usize>) -> Vec<u8> {
        let flat: Vec<u32> = xs
            .flat_map(|x| self.samples[y * self.size.0 + x].clone())
            .collect();
        pack_row(&flat, self.depth)
    }

    pub fn header(&self, out: &mut Vec<u8>, interlaced: bool) {
        out.extend(b"\x89PNG\r\n\x1a\n");
        let mut ihdr = Vec::new();
        ihdr.extend((self.size.0 as u32).to_be_bytes());
        ihdr.extend((self.size.1 as u32).to_be_bytes());
        ihdr.extend([
            self.depth as u8,
            self.color as u8,
            0,
            0,
            u8::from(interlaced),
        ]);
        chunk(out, b"IHDR", &ihdr);

        if self.color == ColorType::Indexed {
            chunk(
                out,
                b"PLTE",
                PALETTE[..(1usize << self.depth).min(PALETTE.len())].as_flattened(),
            );
        }

        if !self.trns.is_empty() {
            chunk(out, b"tRNS", &self.trns);
        }

        if let Some(key) = &self.key {
            let bytes: Vec<u8> = key.iter().flat_map(|&v| (v as u16).to_be_bytes()).collect();
            chunk(out, b"tRNS", &bytes);
        }
    }

    /// Written by the `png` encoder (not interlaced) or by hand (Adam7, filter 0, stored blocks).
    pub fn encode(&self, interlaced: bool) -> Vec<u8> {
        let mut out = Vec::new();

        if !interlaced {
            let mut encoder = Encoder::new(&mut out, self.size.0 as u32, self.size.1 as u32);
            encoder.set_color(self.color);
            encoder.set_depth(depth_of(self.depth));

            if self.color == ColorType::Indexed {
                encoder.set_palette(
                    PALETTE[..(1usize << self.depth).min(PALETTE.len())]
                        .as_flattened()
                        .to_vec(),
                );
            }

            if !self.trns.is_empty() {
                encoder.set_trns(self.trns.clone());
            }

            if let Some(key) = &self.key {
                encoder.set_trns(
                    key.iter()
                        .flat_map(|&v| (v as u16).to_be_bytes())
                        .collect::<Vec<u8>>(),
                );
            }

            let mut writer = encoder.write_header().unwrap();
            let data: Vec<u8> = (0..self.size.1)
                .flat_map(|y| self.row(y, 0..self.size.0))
                .collect();
            writer.write_image_data(&data).unwrap();
            writer.finish().unwrap();
            return out;
        }

        self.header(&mut out, true);
        let mut raw = Vec::new();

        for [x0, y0, dx, dy] in PASSES {
            if x0 >= self.size.0 || y0 >= self.size.1 {
                continue;
            }

            for y in (y0..self.size.1).step_by(dy) {
                raw.push(0);
                raw.extend(self.row(y, (x0..self.size.0).step_by(dx)));
            }
        }

        chunk(&mut out, b"IDAT", &stored(&raw));
        chunk(&mut out, b"IEND", &[]);

        out
    }

    pub fn expected(&self) -> Vec<u32> {
        self.samples
            .iter()
            .map(|s| expected(self.color, self.depth, s, self.key.as_deref(), &self.trns))
            .collect()
    }
}

/// Adam7 passes: first column, first row, column step, row step.
const PASSES: [[usize; 4]; 7] = [
    [0, 0, 8, 8],
    [4, 0, 8, 8],
    [0, 4, 4, 8],
    [2, 0, 4, 4],
    [0, 2, 2, 4],
    [1, 0, 2, 2],
    [0, 1, 1, 2],
];
