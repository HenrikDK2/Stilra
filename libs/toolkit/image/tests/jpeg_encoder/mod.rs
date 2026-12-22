//! Minimal baseline JPEG encoder for generated test corpora.

pub const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
pub const QUANT: f64 = 2.0;

pub struct Bits {
    out: Vec<u8>,
    acc: u32,
    count: u32,
}

impl Bits {
    pub fn put(&mut self, value: u32, length: u32) {
        for bit in (0..length).rev() {
            self.acc = self.acc << 1 | (value >> bit & 1);
            self.count += 1;

            if self.count == 8 {
                self.out.push(self.acc as u8);

                if self.acc as u8 == 0xff {
                    self.out.push(0);
                }

                self.acc = 0;
                self.count = 0;
            }
        }
    }

    pub fn finish(mut self) -> Vec<u8> {
        while self.count != 0 {
            self.put(1, 1);
        }

        self.out
    }
}

pub fn category(value: i32) -> u32 {
    32 - value.unsigned_abs().leading_zeros()
}

pub fn put_value(bits: &mut Bits, value: i32) {
    let size = category(value);
    let coded = if value < 0 { value - 1 } else { value };
    bits.put((coded as u32) & ((1 << size) - 1), size);
}

/// `cos((2 * x + 1) * u * PI / 16)` at `[u][x]`.
static COSINES: std::sync::LazyLock<[[f64; 8]; 8]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|u| {
        std::array::from_fn(|x| ((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / 16.0).cos())
    })
});

/// The quantized 8x8 cosine transform: rows first, then columns.
fn transform(block: &[f64; 64]) -> [i32; 64] {
    let cosines = &*COSINES;
    let mut rows = [0.0; 64];
    let mut coefficients = [0i32; 64];

    for (index, sum) in rows.iter_mut().enumerate() {
        let (samples, cosine) = (&block[index / 8 * 8..][..8], &cosines[index % 8]);
        for x in 0..8 {
            *sum += samples[x] * cosine[x];
        }
    }

    for (index, coefficient) in coefficients.iter_mut().enumerate() {
        let (v, u) = (index / 8, index % 8);
        let mut sum = 0.0;
        for y in 0..8 {
            sum += rows[y * 8 + u] * cosines[v][y];
        }
        let scale = |k: usize| if k == 0 { 0.5f64.sqrt() } else { 1.0 };
        *coefficient = (sum * scale(u) * scale(v) / 4.0 / QUANT).round() as i32;
    }

    coefficients
}

/// One 8x8 block of level-shifted samples to entropy-coded bits; returns the new DC predictor.
pub fn encode_block(bits: &mut Bits, block: &[f64; 64], previous: i32) -> i32 {
    let coefficients = transform(block);

    let difference = coefficients[0] - previous;
    let size = category(difference);
    bits.put(size, 4);
    put_value(bits, difference);
    let mut run = 0;

    for &index in &ZIGZAG[1..] {
        let value = coefficients[index];

        if value == 0 {
            run += 1;
            continue;
        }

        while run > 15 {
            bits.put(0xf0, 8);
            run -= 16;
        }

        bits.put(run << 4 | category(value), 8);
        put_value(bits, value);
        run = 0;
    }

    if run > 0 {
        bits.put(0, 8);
    }

    coefficients[0]
}

pub fn segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend([0xff, marker]);
    out.extend((body.len() as u16 + 2).to_be_bytes());
    out.extend(body);
}

/// One colour plane, edge-replicated to whole 8x8 blocks, with its sampling factors.
struct Plane {
    data: Vec<f64>,
    stride: usize,
    h_factor: usize,
    v_factor: usize,
}

impl Plane {
    /// Level-shifted samples of block `(bx, by)` in a block row and column of the MCU grid.
    fn block(&self, column: usize, row: usize) -> [f64; 64] {
        let rows = self.data.len() / self.stride;
        let mut block = [0.0; 64];

        for (i, sample) in block.iter_mut().enumerate() {
            let sy = (row * 8 + i / 8).min(rows - 1);
            let sx = (column * 8 + i % 8).min(self.stride - 1);
            *sample = self.data[sy * self.stride + sx];
        }

        block
    }
}

fn ycc(pixel: [u8; 3]) -> [f64; 3] {
    let [red, green, blue] = pixel.map(f64::from);
    [
        0.299 * red + 0.587 * green + 0.114 * blue,
        -0.168736 * red - 0.331264 * green + 0.5 * blue + 128.0,
        0.5 * red - 0.418688 * green - 0.081312 * blue + 128.0,
    ]
}

/// Box-averaged plane `channel` at 1/fx, 1/fy resolution.
fn plane(rgb: &[[u8; 3]], size: (usize, usize), channel: usize, factor: (usize, usize)) -> Plane {
    let ((width, height), (fx, fy)) = (size, factor);
    let (pw, ph) = (width.div_ceil(fx), height.div_ceil(fy));
    let stride = pw.div_ceil(8) * 8;
    let rows = ph.div_ceil(8) * 8;
    let mut data = vec![0.0; stride * rows];

    for (i, sample) in data.iter_mut().enumerate() {
        let (x, y) = ((i % stride).min(pw - 1), (i / stride).min(ph - 1));
        let sum: f64 = (0..fx * fy)
            .map(|k| {
                let sx = (x * fx + k % fx).min(width - 1);
                let sy = (y * fy + k / fx).min(height - 1);
                ycc(rgb[sy * width + sx])[channel]
            })
            .sum();

        *sample = sum / (fx * fy) as f64 - 128.0;
    }

    Plane {
        data,
        stride,
        h_factor: 1,
        v_factor: 1,
    }
}

/// Everything before the entropy coded data.
fn headers(size: (usize, usize), planes: &[Plane], exif: Option<&[u8]>, restart: usize) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8];

    if let Some(tiff) = exif {
        let mut body = b"Exif\0\0".to_vec();
        body.extend(tiff);
        segment(&mut out, 0xe1, &body);
    }

    let mut dqt = vec![0];
    dqt.extend([QUANT as u8; 64]);
    segment(&mut out, 0xdb, &dqt);
    let mut sof = vec![8];
    sof.extend((size.1 as u16).to_be_bytes());
    sof.extend((size.0 as u16).to_be_bytes());
    sof.push(planes.len() as u8);

    for (i, plane) in planes.iter().enumerate() {
        sof.extend([
            i as u8 + 1,
            (plane.h_factor as u8) << 4 | plane.v_factor as u8,
            0,
        ]);
    }

    segment(&mut out, 0xc0, &sof);
    let mut dc = vec![0x00];
    let mut counts = [0u8; 16];
    counts[3] = 12;
    dc.extend(counts);
    dc.extend(0..12);
    let mut ac = vec![0x10];
    let mut counts = [0u8; 16];
    counts[7] = 254;
    ac.extend(counts);
    ac.extend(0..=253u8);
    segment(&mut out, 0xc4, &dc);
    segment(&mut out, 0xc4, &ac);

    if restart > 0 {
        segment(&mut out, 0xdd, &(restart as u16).to_be_bytes());
    }

    let mut sos = vec![planes.len() as u8];

    for i in 0..planes.len() {
        sos.extend([i as u8 + 1, 0x00]);
    }

    sos.extend([0, 63, 0]);
    segment(&mut out, 0xda, &sos);

    out
}

/// Baseline JPEG of straight RGB pixels. `sampling` is Y (h, v); chroma is 1x1. `exif` is a
/// TIFF block placed in APP1. Every table is a flat code: 4-bit DC and 8-bit AC symbols.
pub fn encode(
    rgb: &[[u8; 3]],
    size: (usize, usize),
    gray: bool,
    sampling: (usize, usize),
    exif: Option<&[u8]>,
) -> Vec<u8> {
    encode_restart(rgb, size, gray, sampling, exif, 0)
}

/// [`encode`] with a restart marker every `interval` MCUs (0: none).
pub fn encode_restart(
    rgb: &[[u8; 3]],
    size: (usize, usize),
    gray: bool,
    sampling: (usize, usize),
    exif: Option<&[u8]>,
    interval: usize,
) -> Vec<u8> {
    let (hs, vs) = if gray { (1, 1) } else { sampling };
    let mut planes = vec![plane(rgb, size, 0, (1, 1))];
    planes[0].h_factor = hs;
    planes[0].v_factor = vs;

    if !gray {
        planes.push(plane(rgb, size, 1, (hs, vs)));
        planes.push(plane(rgb, size, 2, (hs, vs)));
    }

    let mut out = headers(size, &planes, exif, interval);
    let mut bits = Bits {
        out: Vec::new(),
        acc: 0,
        count: 0,
    };

    let mut predictors = vec![0; planes.len()];
    let columns = size.0.div_ceil(8 * hs);

    for my in 0..size.1.div_ceil(8 * vs) {
        for mx in 0..columns {
            let mcu = my * columns + mx;

            if interval > 0 && mcu > 0 && mcu.is_multiple_of(interval) {
                out.extend(
                    std::mem::replace(
                        &mut bits,
                        Bits {
                            out: Vec::new(),
                            acc: 0,
                            count: 0,
                        },
                    )
                    .finish(),
                );
                out.extend([0xff, 0xd0 + ((mcu / interval - 1) % 8) as u8]);
                predictors.fill(0);
            }

            for (i, plane) in planes.iter().enumerate() {
                for k in 0..plane.h_factor * plane.v_factor {
                    let column = mx * plane.h_factor + k % plane.h_factor;
                    let row = my * plane.v_factor + k / plane.h_factor;
                    let block = plane.block(column, row);
                    predictors[i] = encode_block(&mut bits, &block, predictors[i]);
                }
            }
        }
    }

    out.extend(bits.finish());
    out.extend([0xff, 0xd9]);
    out
}

/// Smooth image: gradients with a gentle sinusoid, so chroma subsampling stays near-lossless.
pub fn smooth(width: usize, height: usize) -> Vec<[u8; 3]> {
    (0..width * height)
        .map(|i| {
            let (x, y) = ((i % width) as f64, (i / width) as f64);
            [
                (255.0 * x / width as f64) as u8,
                (255.0 * y / height as f64) as u8,
                (128.0 + 100.0 * ((x + y) / 9.0).sin()) as u8,
            ]
        })
        .collect()
}
