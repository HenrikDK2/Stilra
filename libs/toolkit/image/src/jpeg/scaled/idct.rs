//! Reduced inverse DCT: an 8x8 coefficient block straight to N x N samples (N = 4, 2, 1).
//!
//! The N-point inverse transform keeps the 8-point normalisation and only the N x N lowest
//! frequencies: `f(x) = 1/2 * sum(u < N) C(u) F(u) cos((2x + 1) u pi / 2N)` per axis, with
//! `C(0) = 1/sqrt(2)`, else 1. Each output sample then approximates the mean of the
//! (8/N) x (8/N) samples the full transform would give; at N = 1 it is exactly `F(0) / 8`.

/// Fixed-point fraction bits of the basis table.
const FRACTION: u32 = 13;
/// Level shift of 8-bit samples (A.3.1).
const CENTER: i64 = 128;

/// Basis tables `T[x * n + u]` for n = 1, 2, 4, 8 points, fixed point.
pub(super) struct Basis([Vec<i64>; 4]);

impl Basis {
    pub(super) fn new() -> Basis {
        Basis([1, 2, 4, 8].map(|n: usize| {
            (0..n * n)
                .map(|i| {
                    let (x, u) = (i / n, i % n);
                    let scale = if u == 0 {
                        std::f64::consts::FRAC_1_SQRT_2
                    } else {
                        1.0
                    };
                    let angle =
                        (2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / (2 * n) as f64;
                    (0.5 * scale * angle.cos() * f64::from(1 << FRACTION)).round() as i64
                })
                .collect()
        }))
    }

    fn get(&self, n: usize) -> &[i64] {
        &self.0[n.trailing_zeros() as usize]
    }
}

fn clamp(value: i64) -> u8 {
    value.clamp(0, 255) as u8
}

/// Writes `width` x `height` samples (each 1, 2, 4 or 8) of `block` (natural order,
/// dequantised) at `out[0]`, rows `stride` apart. Without `ac` coefficients every sample is
/// the DC mean.
pub(super) fn reduced(
    basis: &Basis,
    block: &[i32; 64],
    (width, height): (usize, usize),
    out: &mut [u8],
    stride: usize,
    ac: bool,
) {
    if !ac || (width, height) == (1, 1) {
        let mean = clamp((i64::from(block[0]) + 4).div_euclid(8) + CENTER);

        for y in 0..height {
            out[y * stride..y * stride + width].fill(mean);
        }

        return;
    }

    macro_rules! sizes {
        ($(($w:literal, $h:literal)),*) => {
            match (width, height) {
                $(($w, $h) => transform::<$w, $h>(basis, block, out, stride),)*
                _ => unreachable!("block sizes are powers of two up to 8"),
            }
        };
    }

    sizes!(
        (1, 2),
        (1, 4),
        (1, 8),
        (2, 1),
        (2, 2),
        (2, 4),
        (2, 8),
        (4, 1),
        (4, 2),
        (4, 4),
        (4, 8),
        (8, 1),
        (8, 2),
        (8, 4),
        (8, 8)
    );
}

/// Separable `W` x `H` transform of the low-frequency corner; all-zero rows are skipped.
fn transform<const W: usize, const H: usize>(
    basis: &Basis,
    block: &[i32; 64],
    out: &mut [u8],
    stride: usize,
) {
    let across = &basis.get(W)[..W * W];
    let down = &basis.get(H)[..H * H];
    let mut rows = [[0i64; W]; H];
    let mut used = [false; H];

    for v in 0..H {
        let coefficients = &block[v * 8..v * 8 + W];

        if coefficients.iter().all(|&c| c == 0) {
            continue;
        }

        used[v] = true;

        for (x, sum) in rows[v].iter_mut().enumerate() {
            let weights = &across[x * W..x * W + W];
            *sum = (0..W)
                .map(|u| i64::from(coefficients[u]) * weights[u])
                .sum();
        }
    }

    let half = 1i64 << (2 * FRACTION - 1);

    for y in 0..H {
        let mut sums = [half; W];

        for v in (0..H).filter(|&v| used[v]) {
            let weight = down[y * H + v];
            sums.iter_mut()
                .zip(&rows[v])
                .for_each(|(sum, &row)| *sum += row * weight);
        }

        let line = &mut out[y * stride..y * stride + W];
        line.iter_mut()
            .zip(sums)
            .for_each(|(sample, sum)| *sample = clamp((sum >> (2 * FRACTION)) + CENTER));
    }
}

/// YCbCr (JFIF) to packed opaque RGB, 16-bit fixed point.
pub(super) fn ycc_to_rgb(y: u8, cb: u8, cr: u8) -> u32 {
    const ONE: i32 = 1 << 16;
    let fixed = |value: f64| (value * f64::from(ONE)).round() as i32;
    let (y, cb, cr) = (
        i32::from(y) * ONE + ONE / 2,
        i32::from(cb) - 128,
        i32::from(cr) - 128,
    );
    let channel = |value: i32| (value >> 16).clamp(0, 255) as u8;
    let red = channel(y + fixed(1.402) * cr);
    let green = channel(y - fixed(0.344_136) * cb - fixed(0.714_136) * cr);
    let blue = channel(y + fixed(1.772) * cb);

    u32::from_be_bytes([255, red, green, blue])
}
