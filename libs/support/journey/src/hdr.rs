//! HDR cases: the fixture display, config and status, PQ codes, and the decode that
//! maps an HDR frame back to SDR codes for comparison with an SDR-mode frame.
//!
//! The fixture panel (`$XDG_CONFIG_HOME/stilra/fixture.edid`, read by the headless
//! backend at boot and on every reload) has DCI-P3-like primaries, a D65 white and a
//! 400 nit frame-average, so SDR white in HDR mode is 400 nits. Expected codes are
//! computed here the way the compositor converts (sRGB 2.2 -> linear -> SDR-to-BT.2020
//! matrix -> nits -> PQ), never stored.

mod color;

use crate::{Frame, Journey};
use color::{Matrix, apply, invert, matrix};
use std::path::PathBuf;
use stilra_wm_control::Compositor;

pub use stilra_wm_control::Codes;

/// `[[x, y]; 4]`: red, green, blue, white chromaticities.
pub type Primaries = [[f64; 2]; 4];

/// The fixture panel, 10-bit xy as in its EDID.
pub const PRIMARIES: Primaries = [
    [0.680, 0.320],
    [0.265, 0.690],
    [0.150, 0.060],
    [0.3127, 0.3290],
];
/// SDR white in HDR mode on the fixture: its EDID frame-average, 50 * 2^(96/32) nits.
pub const WHITE: f64 = 400.0;
const FRAME_AVERAGE_CODE: u8 = 96;
const PEAK_CODE: u8 = 97;
/// Decoded SDR codes may differ by one step from the SDR frame (rounding of 10-bit PQ).
pub const TOLERANCE: u8 = 1;
/// Harness default config (`Options` prepends the same).
const BASE: &str = "animations {\n enabled = no\n}\n";

/// The fixture EDID: base block plus a CTA block whose HDR static metadata names
/// SMPTE ST 2084, peak code 97 and frame-average code 96.
pub fn edid(primaries: &Primaries) -> Vec<u8> {
    let mut base = vec![0u8; 128];
    base[0..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    base[8..10].copy_from_slice(&[0x4E, 0x8C]); // STL
    (base[18], base[19], base[20], base[21], base[22]) = (1, 4, 0xB5, 60, 34);
    let codes = primaries
        .iter()
        .flatten()
        .map(|v| (v * 1024.0).round() as u16);
    let mut low = [0u8; 2];

    for (index, code) in codes.enumerate() {
        base[27 + index] = (code >> 2) as u8;
        low[index / 4] |= ((code & 3) as u8) << (6 - 2 * (index % 4));
    }

    (base[25], base[26]) = (low[0], low[1]);
    base[0x26..0x36].fill(1);

    for slot in 0..4 {
        base[0x36 + 18 * slot + 3] = 0x10;
    }

    base[126] = 1;
    checksum(&mut base);
    let mut block = vec![0u8; 128];
    block[0..4].copy_from_slice(&[0x02, 3, 4 + 7, 0]);
    block[4..11].copy_from_slice(&[0xE0 | 6, 6, 0x05, 0x01, PEAK_CODE, FRAME_AVERAGE_CODE, 0]);
    checksum(&mut block);
    base.extend(block);

    base
}

/// The fixture EDID as a Samsung C49G95T: manufacturer SAM, name descriptor.
pub fn g9_edid() -> Vec<u8> {
    let mut raw = edid(&PRIMARIES);
    raw[8..10].copy_from_slice(&[0x4C, 0x2D]);
    raw[0x36..0x36 + 18].copy_from_slice(b"\0\0\0\xfc\0C49G95T\n     ");
    checksum(&mut raw[..128]);

    raw
}

fn checksum(block: &mut [u8]) {
    let sum = block[..127]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    block[127] = 0u8.wrapping_sub(sum);
}

/// Config text: `hdr = <mode>` (`yes`, `no`, `auto`, `off`) on WM-1, `None` leaving
/// the display default; `output` settings for every output such as
/// ` sdr-gamut = native\n`; and any further top-level `extra`.
pub fn config(hdr: Option<&str>, output: &str, extra: &str) -> String {
    let mode = hdr.map_or(String::new(), |mode| {
        format!("output WM-1 {{\n hdr = {mode}\n}}\n")
    });

    format!("{BASE}output {{\n{output}}}\n{mode}{extra}")
}

/// Unrounded PQ signal of `nits`, times 1023.
pub fn pq_exact(nits: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = PQ;
    let power = (nits.max(0.0) / 10000.0).powf(m1);

    1023.0 * ((c1 + c2 * power) / (1.0 + c3 * power)).powf(m2)
}

/// PQ code (10 bit) of `nits`.
pub fn pq_code(nits: f64) -> u16 {
    pq_exact(nits).round() as u16
}

/// Nits of PQ `code`.
pub fn pq_nits(code: u16) -> f64 {
    let (m1, m2, c1, c2, c3) = PQ;
    let power = (f64::from(code) / 1023.0).powf(1.0 / m2);

    10000.0 * ((power - c1).max(0.0) / (c2 - c3 * power)).powf(1.0 / m1)
}

const PQ: (f64, f64, f64, f64, f64) = (
    2610.0 / 16384.0,
    2523.0 / 4096.0 * 128.0,
    3424.0 / 4096.0,
    2413.0 / 4096.0 * 32.0,
    2392.0 / 4096.0 * 32.0,
);

/// PQ codes of SDR `rgb` on the fixture in HDR mode at SDR white `white` nits.
pub fn encode(rgb: [u8; 3], native: bool, white: f64) -> [u16; 3] {
    ideal(rgb, native, white).map(|code| code.round() as u16)
}

/// Exact (unrounded) PQ codes of SDR `rgb` at SDR white `white` nits.
pub fn ideal(rgb: [u8; 3], native: bool, white: f64) -> [f64; 3] {
    exact(rgb.map(|c| (f64::from(c) / 255.0).powf(2.2)), native, white)
}

/// PQ codes of relative sRGB-primaries `light` (0..=1 of SDR white) in HDR mode.
pub fn encode_light(light: [f64; 3], native: bool, white: f64) -> [u16; 3] {
    exact(light, native, white).map(|code| code.round() as u16)
}

fn exact(light: [f64; 3], native: bool, white: f64) -> [f64; 3] {
    apply(matrix(native), light).map(|channel| pq_exact(white * channel))
}

/// PQ codes back to the SDR codes they encode (gamma 2.2, 8 bit) at white 400.
pub struct Decoder {
    inverse: Matrix,
    native: bool,
    light: Vec<f64>,
}

impl Decoder {
    pub fn new(native: bool) -> Self {
        Self {
            inverse: invert(matrix(native)),
            native,
            light: (0..1024).map(|code| pq_nits(code) / WHITE).collect(),
        }
    }

    pub fn decode(&self, codes: [u16; 3]) -> [u8; 3] {
        let linear = apply(&self.inverse, codes.map(|c| self.light[usize::from(c)]));

        linear.map(|v| (255.0 * v.max(0.0).powf(1.0 / 2.2)).round().min(255.0) as u8)
    }

    /// Decoded difference to `want`, `None` when only quantisation explains it: near
    /// black gamma 2.2 is steeper than 10-bit PQ resolves after the inverse matrix, so
    /// a pixel whose codes are within one PQ step of the exact encoding passes.
    fn difference(&self, codes: [u16; 3], want: [u8; 3]) -> Option<u8> {
        let got = self.decode(codes);
        let difference = crate::frame::distance(got, want);

        if difference <= TOLERANCE {
            return Some(difference);
        }

        let exact = encode(want, self.native, WHITE);
        let quantized = codes.iter().zip(exact).all(|(c, e)| c.abs_diff(e) <= 1);

        (!quantized).then_some(difference)
    }
}

/// A failing pixel: `(x, y)`, SDR code, decoded code, PQ codes.
pub type Mismatch = ((usize, usize), [u8; 3], [u8; 3], [u16; 3]);

/// An HDR frame decoded against an SDR frame of the same scene.
#[derive(Debug, Default)]
pub struct Comparison {
    /// Largest decoded difference that counts.
    pub largest: u8,
    /// Pixels over [`TOLERANCE`]; `quantized` pixels count as within it.
    pub failing: usize,
    pub quantized: usize,
    /// Up to four failing pixels: `(x, y)`, SDR code, decoded code, PQ codes.
    pub worst: Vec<Mismatch>,
}

/// An HDR pixel's codes with the SDR codes it must decode to.
type Key = ([u16; 3], [u8; 3]);

/// The slot of a pair in the table of answers. Dither varies the low bits of each code, so
/// neighbouring pixels keep their own slots.
fn slot([red, green, blue]: [u16; 3], [r, g, b]: [u8; 3]) -> usize {
    let codes = red ^ green.rotate_left(4) ^ blue.rotate_left(8);
    let colors = u16::from(r) ^ u16::from(g).rotate_left(5) ^ u16::from(b).rotate_left(10);

    usize::from(codes ^ colors.rotate_left(3))
}

/// Decodes every pixel of `hdr` and compares it with `sdr`.
pub fn compare(hdr: &Codes, sdr: &Frame, native: bool) -> Comparison {
    assert_eq!(
        (hdr.width, hdr.height),
        (sdr.width, sdr.height),
        "frame sizes"
    );
    let decoder = Decoder::new(native);
    // Answers by slot; a pair that finds another one there is computed again. A hash map
    // spends seconds per case on hashing, as test crates are not optimized.
    let mut answers: Vec<Option<(Key, Option<u8>)>> = vec![None; 1 << 16];
    let mut result = Comparison::default();

    for (index, &codes) in hdr.rgb.iter().enumerate() {
        let (x, y) = (index % hdr.width, index / hdr.width);
        let want = sdr.rgb(x, y);
        let answer = &mut answers[slot(codes, want)];
        let difference = match *answer {
            Some((key, difference)) if key == (codes, want) => difference,
            _ => {
                let difference = decoder.difference(codes, want);
                *answer = Some(((codes, want), difference));
                difference
            }
        };

        match difference {
            None => result.quantized += 1,
            Some(d) if d > TOLERANCE => {
                result.failing += 1;
                result.largest = result.largest.max(d);

                if result.worst.len() < 4 {
                    result
                        .worst
                        .push(((x, y), want, decoder.decode(codes), codes));
                }
            }
            Some(_) => {}
        }
    }

    result
}

/// The first pixel on a `grid` whose codes are within `tolerance` of `want`.
pub fn find(codes: &Codes, want: [u16; 3], tolerance: u16, grid: usize) -> Option<(usize, usize)> {
    (0..codes.height).step_by(grid).find_map(|y| {
        (0..codes.width).step_by(grid).find_map(|x| {
            let got = codes.at(x, y);
            got.iter()
                .zip(want)
                .all(|(g, w)| g.abs_diff(w) <= tolerance)
                .then_some((x, y))
        })
    })
}

/// Largest channel code on a `grid`.
pub fn brightest(codes: &Codes, grid: usize) -> u16 {
    (0..codes.height)
        .step_by(grid)
        .flat_map(|y| (0..codes.width).step_by(grid).map(move |x| (x, y)))
        .map(|(x, y)| codes.at(x, y).into_iter().max().unwrap_or(0))
        .max()
        .unwrap_or(0)
}

impl<C: Compositor> Journey<C> {
    /// Installs `edid` as the fixture display; the next reload reads it.
    pub fn fixture_edid(&mut self, edid: &[u8]) {
        install_edid(edid);
    }

    /// Writes `text` as the user config and reloads it; returns the config errors.
    pub fn configure(&mut self, text: &str) -> Vec<String> {
        let path = config_path();
        std::fs::create_dir_all(path.parent().expect("config dir")).expect("config dir");
        std::fs::write(&path, text).expect("write the config");
        let errors = self.reload_config();
        self.advance(std::time::Duration::ZERO);

        errors
    }

    /// `stilra hdr <words>` as the compositor answers it on the control socket.
    pub fn hdr(&mut self, words: &str) -> Result<String, String> {
        self.ctl(&format!("hdr {words}"))
    }

    /// `hdr status`, which must succeed.
    pub fn hdr_status(&mut self) -> String {
        self.hdr("status").expect("hdr status")
    }

    /// Serves until a presented HDR frame satisfies `ready`, and returns it.
    pub fn until_codes(&mut self, what: &str, mut ready: impl FnMut(&Codes) -> bool) -> Codes {
        // Below the `until` limit: its timeout shot cannot read HDR frames, so fail here
        // with the codes last seen instead.
        const LIMIT: u64 = 3_500_000_000;
        let start = stilra_sys::time::monotonic_ns();
        let mut found = None;
        let mut last = None;
        self.until(what, |journey| {
            let codes = journey.signals_hdr().then(|| journey.codes());
            last = codes.as_ref().map(|codes| codes.at(120, 120));
            found = codes.filter(|codes| ready(codes));
            let late = stilra_sys::time::monotonic_ns().saturating_sub(start) > LIMIT;
            found.is_some() || late
        });

        found.unwrap_or_else(|| {
            panic!("waiting for {what}: no such HDR frame; (120, 120) shows {last:?}")
        })
    }

    /// Waits until the presented frame, in either mode, stays unchanged over `span` of
    /// virtual time: fades (dim veil, night light, crossfades) have finished.
    pub fn until_quiet(&mut self, span: std::time::Duration) {
        let mut last = self.shown();
        self.until("the frame to stay unchanged", |journey| {
            journey.advance(span);
            let now = journey.shown();
            let same = now == last;
            last = now;
            same
        });
    }

    /// The presented frame: PQ codes in HDR mode, BGRA in SDR mode. Kept as the frame's
    /// own samples, so comparing two is a slice compare, not a per-pixel conversion
    /// (unoptimized, that cost seconds per case).
    fn shown(&mut self) -> Shown {
        if self.signals_hdr() {
            Shown::Hdr(self.codes().rgb)
        } else {
            Shown::Sdr(self.frame().bgra)
        }
    }

    /// Starts the bench client (`examples/flow-client` of wm) with `args`, through a
    /// link named `flow-<mode>-<n>` so each instance keeps a log of its own.
    pub fn flow(&mut self, args: &[&str]) -> usize {
        let link = self.flow_link(args);

        self.launch(&link, args)
    }

    /// [`flow`](Self::flow) with `env` and a stdin pipe for the client's line commands
    /// ([`App::send`](crate::App::send)).
    pub fn flow_piped(&mut self, args: &[&str], env: &[(&str, &str)]) -> usize {
        let link = self.flow_link(args);

        self.launch_piped(&link, args, env)
    }

    fn flow_link(&self, args: &[&str]) -> String {
        let bin = self.home().with_file_name("bin");
        std::fs::create_dir_all(&bin).expect("bin dir");
        let count = std::fs::read_dir(&bin).expect("bin dir").count();
        let mode = args.first().copied().unwrap_or("window");
        let link = bin.join(format!("flow-{mode}-{count}"));
        std::os::unix::fs::symlink(flow_client(), &link).expect("link flow-client");

        link.to_str().expect("utf-8 path").to_owned()
    }
}

/// The compositor's user config file (`wm::testing::Fixture::config_path`), in the case's
/// private config home.
fn config_path() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .expect("XDG_CONFIG_HOME in the case environment")
        .join("stilra/config")
}

/// Writes `edid` as the fixture display the headless backend reads (boot and reload).
pub fn install_edid(edid: &[u8]) {
    let path = config_path().with_file_name("fixture.edid");
    std::fs::create_dir_all(path.parent().expect("config dir")).expect("config dir");
    std::fs::write(path, edid).expect("write fixture.edid");
}

/// One presented frame as [`Journey::until_quiet`] compares it.
#[derive(PartialEq)]
enum Shown {
    Hdr(Vec<[u16; 3]>),
    Sdr(Vec<u8>),
}

/// `<target>/<profile>/examples/flow-client`, built with wm's tests.
fn flow_client() -> PathBuf {
    let exe = std::env::current_exe().expect("test executable");

    exe.ancestors()
        .map(|dir| dir.join("examples/flow-client"))
        .find(|client| client.exists())
        .unwrap_or_else(|| panic!("no examples/flow-client above {}", exe.display()))
}

#[cfg(test)]
mod tests;
