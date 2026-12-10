//! Expectations for HDR and capture cases, computed independently of the compositor:
//! the headless fixture EDID, the SDR-to-PQ transform the compositor must reproduce,
//! the HDR report's `name: value` lines, and the fixture monitor files.
//!
//! The math mirrors `scripts/journey/hdr_sdr_match.py` and `hdr_decode.py`; numeric
//! expectations live here and in the cases, nothing visual is stored.

use std::path::PathBuf;

/// Fixture panel: DCI-P3-like primaries, D65 white, as 10-bit EDID xy.
pub const PRIMARIES: [[f64; 2]; 4] = [
    [0.680, 0.320],
    [0.265, 0.690],
    [0.150, 0.060],
    [0.3127, 0.3290],
];
const SRGB: [[f64; 2]; 4] = [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], [0.3127, 0.3290]];
const BT2020: [[f64; 2]; 4] = [
    [0.708, 0.292],
    [0.170, 0.797],
    [0.131, 0.046],
    [0.3127, 0.3290],
];
/// `50 * 2^(96/32)` = 400 nits frame-average: the fixture's SDR white.
const FRAME_AVERAGE_CODE: u8 = 96;
const PEAK_CODE: u8 = 97;
/// SDR white of the fixture EDID, nits.
pub const WHITE: f64 = 400.0;
/// Monitor id of [`edid`] on output WM-1.
pub const STL_ID: &str = "STL-0000-WM-1";
/// Monitor id of [`g9_edid`] on output WM-1.
pub const SAM_ID: &str = "SAM-0000-WM-1";

type Matrix = [[f64; 3]; 3];

fn checksum(block: &mut [u8]) {
    let sum = block[..127]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    block[127] = sum.wrapping_neg();
}

/// The headless HDR fixture EDID: manufacturer STL, 10 bits, an HDR static metadata
/// block (PQ, peak code 97, frame-average 400 nits).
pub fn edid() -> Vec<u8> {
    let mut base = [0u8; 128];
    base[0..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    base[8..10].copy_from_slice(&[0x4E, 0x8C]);
    (base[18], base[19], base[20], base[21], base[22]) = (1, 4, 0xB5, 60, 34);
    let codes: Vec<u16> = PRIMARIES
        .iter()
        .flatten()
        .map(|value| (value * 1024.0).round() as u16)
        .collect();
    let mut low = [0u8; 2];

    for (index, code) in codes.iter().enumerate() {
        base[27 + index] = (code >> 2) as u8;
        low[index / 4] |= ((code & 3) as u8) << (6 - 2 * (index % 4));
    }

    base[25..27].copy_from_slice(&low);
    base[0x26..0x36].fill(1);

    for slot in 0..4 {
        base[0x36 + 18 * slot + 3] = 0x10;
    }

    base[126] = 1;
    checksum(&mut base);
    let mut block = [0u8; 128];
    block[0..4].copy_from_slice(&[0x02, 3, 4 + 7, 0]);
    block[4..11].copy_from_slice(&[0xE0 | 6, 6, 0x05, 0x01, PEAK_CODE, FRAME_AVERAGE_CODE, 0]);
    checksum(&mut block);

    [base, block].concat()
}

/// [`edid`] as a Samsung C49G95T (manufacturer SAM, a name descriptor): its luminance
/// table gives the brightness range 60..350.
pub fn g9_edid() -> Vec<u8> {
    let mut raw = edid();
    raw[8..10].copy_from_slice(&[0x4C, 0x2D]);
    raw[0x36..0x36 + 18].copy_from_slice(b"\0\0\0\xfc\0C49G95T\n     ");
    checksum(&mut raw[..128]);

    raw
}

/// `$XDG_CONFIG_HOME/stilra/<name>` of the case environment.
pub fn config_file(name: &str) -> PathBuf {
    let home = std::env::var_os("XDG_CONFIG_HOME").expect("case XDG_CONFIG_HOME");
    PathBuf::from(home).join("stilra").join(name)
}

/// `$XDG_STATE_HOME/stilra/monitors/<id>`: the per-monitor state file.
pub fn monitor_state(id: &str) -> PathBuf {
    let home = std::env::var_os("XDG_STATE_HOME").expect("case XDG_STATE_HOME");
    PathBuf::from(home).join("stilra/monitors").join(id)
}

/// Writes the fixture EDID the headless backend reads as its monitor.
pub fn install_edid(bytes: &[u8]) {
    let path = config_file("fixture.edid");
    std::fs::create_dir_all(path.parent().expect("config dir")).expect("create config dir");
    std::fs::write(path, bytes).expect("write fixture.edid");
}

/// The harness config plus HDR on WM-1 and `output` lines (` sdr-gamut = native`).
pub fn hdr_config(hdr: bool, output: &str) -> String {
    let hdr = if hdr { "yes" } else { "no" };

    format!(
        "animations {{\n enabled = no\n}}\noutput {{\n{output}}}\n\
         output WM-1 {{\n hdr = {hdr}\n}}\n"
    )
}

/// The value of the `name: value` line of a report.
pub fn field<'a>(report: &'a str, name: &str) -> &'a str {
    let prefix = format!("{name}: ");
    report
        .lines()
        .find_map(|line| line.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("{name} missing from report:\n{report}"))
}

/// Unrounded PQ signal of `nits`, times 1023.
pub fn pq_exact(nits: f64) -> f64 {
    let (m1, m2) = (2610. / 16384., 2523. / 4096. * 128.);
    let (c1, c2, c3) = (3424. / 4096., 2413. / 4096. * 32., 2392. / 4096. * 32.);
    let power = (nits.max(0.) / 10000.).powf(m1);

    1023. * ((c1 + c2 * power) / (1. + c3 * power)).powf(m2)
}

/// The 10-bit PQ code of `nits`.
pub fn pq_code(nits: f64) -> u16 {
    pq_exact(nits).round() as u16
}

fn mul(left: &Matrix, right: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|col| (0..3).map(|k| left[row][k] * right[k][col]).sum())
    })
}

fn invert(matrix: &Matrix) -> Matrix {
    let cofactor = |row: usize, col: usize| {
        let at = |dr: usize, dc: usize| matrix[(row + dr) % 3][(col + dc) % 3];
        at(1, 1) * at(2, 2) - at(1, 2) * at(2, 1)
    };

    let det: f64 = (0..3).map(|col| matrix[0][col] * cofactor(0, col)).sum();

    std::array::from_fn(|row| std::array::from_fn(|col| cofactor(col, row) / det))
}

fn apply(matrix: &Matrix, vector: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|row| (0..3).map(|k| matrix[row][k] * vector[k]).sum())
}

fn basis(primaries: &[[f64; 2]; 4]) -> Matrix {
    let xyz = primaries.map(|[x, y]| [x / y, 1.0, (1. - x - y) / y]);
    let columns: Matrix = std::array::from_fn(|row| std::array::from_fn(|col| xyz[col][row]));
    let scale = apply(&invert(&columns), xyz[3]);

    std::array::from_fn(|row| std::array::from_fn(|col| columns[row][col] * scale[col]))
}

/// Linear SDR RGB to linear BT.2020 RGB, as the compositor builds it for `sdr-gamut`.
fn matrix(native: bool) -> Matrix {
    let quantized = PRIMARIES.map(|point| point.map(|value| (value * 1024.).round() / 1024.));
    let source = basis(if native { &quantized } else { &SRGB });
    let m = mul(&invert(&basis(&BT2020)), &source);

    if !native {
        return m;
    }

    m.map(|row| {
        let row = row.map(|value| value.max(0.));
        let sum: f64 = row.iter().sum();

        if (sum - 1.).abs() < 0.02 {
            row.map(|value| value / sum)
        } else {
            row
        }
    })
}

/// Exact (unrounded) PQ codes of an sRGB code triple at SDR white `white` nits.
pub fn ideal(rgb: [u8; 3], native: bool, white: f64) -> [f64; 3] {
    let light = rgb.map(|value| (f64::from(value) / 255.).powf(2.2));

    apply(&matrix(native), light).map(|value| pq_exact(white * value))
}

/// Rounded PQ codes of an sRGB code triple on the fixture (400 nit white).
pub fn expected(rgb: [u8; 3], native: bool) -> [u16; 3] {
    ideal(rgb, native, WHITE).map(|code| code.round() as u16)
}

/// One image of an Xcursor file: opaque pixels as `(dx, dy, [r, g, b])` from the hotspot.
pub struct Sprite {
    pub nominal: u32,
    pub opaque: Vec<(i32, i32, [u8; 3])>,
}

/// The `cursors` directory of the Sunity theme on `XCURSOR_PATH` (the session default).
pub fn cursor_theme() -> PathBuf {
    let paths = std::env::var("XCURSOR_PATH").expect("XCURSOR_PATH names the cursor themes");
    paths
        .split(':')
        .map(|root| PathBuf::from(root).join("Sunity-cursors/cursors"))
        .find(|dir| dir.is_dir())
        .unwrap_or_else(|| panic!("no Sunity-cursors theme on XCURSOR_PATH {paths}"))
}

/// Every image of the first of `names` the theme has (pointer_feedback.py cursor_image).
pub fn sprites(names: &[&str]) -> Vec<Sprite> {
    let root = cursor_theme();
    let Some(path) = names
        .iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file())
    else {
        return Vec::new();
    };
    let data = std::fs::read(&path).expect("read the cursor file");
    let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    assert_eq!(&data[..4], b"Xcur", "{}", path.display());
    let (header, count) = (word(4) as usize, word(12) as usize);
    let mut sprites = Vec::new();

    for index in 0..count {
        let entry = header + 12 * index;

        if word(entry) != 0xFFFD_0002 {
            continue;
        }

        let at = word(entry + 8) as usize;
        let (size, width, height) = (word(at) as usize, word(at + 16), word(at + 20));
        let (hot_x, hot_y) = (word(at + 24) as i32, word(at + 28) as i32);
        let opaque = (0..width * height)
            .filter_map(|pixel| {
                let argb = word(at + size + 4 * pixel as usize);
                let [blue, green, red, alpha] = argb.to_le_bytes();
                let (col, row) = ((pixel % width) as i32, (pixel / width) as i32);

                (alpha == 255).then_some((col - hot_x, row - hot_y, [red, green, blue]))
            })
            .collect();
        sprites.push(Sprite {
            nominal: word(entry + 4),
            opaque,
        });
    }

    sprites
}

/// Every channel of `got` within `tolerance` codes of `want`.
pub fn near(got: [u16; 3], want: [u16; 3], tolerance: u16) -> bool {
    got.iter()
        .zip(want)
        .all(|(got, want)| got.abs_diff(want) <= tolerance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_is_the_400_nit_code() {
        // 400 nits is PQ code 668 of 1023 (hdr_sdr_match.py: pq_code(400)).
        assert_eq!(pq_code(WHITE), 668);
        assert_eq!(expected([255; 3], true), [668; 3]);
        assert_eq!(expected([255; 3], false), [668; 3]);
        assert_ne!(expected([255, 0, 0], true), expected([255, 0, 0], false));
    }

    #[test]
    fn edids_are_valid_blocks() {
        for raw in [edid(), g9_edid()] {
            assert_eq!(raw.len(), 256);

            for block in raw.chunks(128) {
                assert_eq!(block.iter().fold(0u8, |s, b| s.wrapping_add(*b)), 0);
            }
        }
    }
}
