//! Pure display capability decoding. Timing dimensions and blanking are per frame.
#![forbid(unsafe_code)]
mod cta;
mod displayid;
mod metadata;
pub use displayid::{DynamicRange, Luminance};
pub use metadata::{Eotf, Mastering, Overrides, VrrPolicy, hdr_output_metadata};
mod timings;
pub use cta::{Colorimetry, Hdr, VideoCapability, Vrr, VrrKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Edid,
    Cta,
    DisplayId,
    Override,
}

#[derive(Clone, Debug)]
pub struct Field<T> {
    pub value: T,
    pub source: Source,
}

impl Source {
    fn field<T>(self, value: T) -> Field<T> {
        Field {
            value,
            source: self,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub width: u32,
    pub height: u32,
    pub hblank: u32,
    pub vblank: u32,
    pub clock_khz: u32,
    pub interlaced: bool,
}

impl Timing {
    pub fn refresh_hz(self) -> f64 {
        f64::from(self.clock_khz) * if self.interlaced { 2000. } else { 1000. }
            / ((f64::from(self.width) + f64::from(self.hblank))
                * (f64::from(self.height) + f64::from(self.vblank)))
    }
}

#[derive(Clone, Debug)]
pub struct Mode {
    pub timing: Timing,
    pub sources: Vec<Source>,
    pub preferred_by: Vec<Source>,
}

pub type Xy = [f64; 2];
/// Red, green, blue and white, in CIE 1931 xy.
pub type Primaries = [Xy; 4];
#[derive(Debug)]
pub struct RangeLimits {
    pub vertical_hz: [u16; 2],
    pub horizontal_khz: [u16; 2],
    pub max_clock_mhz: u16,
}

#[derive(Debug, Default)]
pub struct Capabilities {
    pub manufacturer: Option<Field<String>>,
    pub product: Option<Field<u16>>,
    pub serial: Option<Field<u32>>,
    pub serial_text: Option<Field<String>>,
    pub name: Option<Field<String>>,
    pub size_mm: Option<Field<[f64; 2]>>,
    pub primaries: Option<Field<Primaries>>,
    pub max_bpc: Option<Field<u8>>,
    pub limits: Option<Field<RangeLimits>>,
    pub hdr: Hdr,
    pub reference_white_nits: Option<Field<f64>>,
    pub vrr_policy: Option<Field<VrrPolicy>>,
    pub vrr: Option<Field<Vrr>>,
    pub allm: Option<Field<bool>>,
    pub colorimetry: Option<Field<Colorimetry>>,
    pub video_capability: Option<Field<VideoCapability>>,
    pub vics: Vec<Field<u8>>,
    pub displayid_luminance: Option<Field<displayid::Luminance>>,
    pub dynamic_range: Option<Field<displayid::DynamicRange>>,
    pub modes: Vec<Mode>,
    pub unsupported: Vec<Field<u8>>,
}

pub type Error = &'static str;
fn le(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn checksum(b: &[u8]) -> bool {
    b.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0
}

impl Capabilities {
    fn mode(&mut self, timing: Timing, source: Source, preferred: bool) {
        if let Some(m) = self.modes.iter_mut().find(|m| m.timing == timing) {
            if !m.sources.contains(&source) {
                m.sources.push(source)
            }
            if preferred && !m.preferred_by.contains(&source) {
                m.preferred_by.push(source)
            }
        } else {
            self.modes.push(Mode {
                timing,
                sources: vec![source],
                preferred_by: if preferred { vec![source] } else { vec![] },
            })
        }
    }

    fn detailed(&mut self, b: &[u8], source: Source, preferred: bool) -> Result<(), Error> {
        if b.len() != 18 {
            return Err("invalid detailed timing length");
        }
        let pair = |i: usize, high: u8| u32::from(b[i]) + (u32::from(high) << 8);
        let width = pair(2, b[4] >> 4);
        let mut height = pair(5, b[7] >> 4);
        let hblank = pair(3, b[4] & 15);
        let mut vblank = pair(6, b[7] & 15);
        if width == 0 || height == 0 {
            return Err("empty detailed timing");
        }
        let interlaced = b[17] & 128 != 0;
        if interlaced {
            height *= 2;
            vblank = vblank * 2 + 1
        }
        self.mode(
            Timing {
                width,
                height,
                hblank,
                vblank,
                clock_khz: u32::from(le(b, 0)) * 10,
                interlaced,
            },
            source,
            preferred,
        );
        Ok(())
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
pub fn parse(bytes: &[u8]) -> Result<Capabilities, Error> {
    let b = bytes.get(..128).ok_or("truncated EDID base")?;
    if b[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return Err("invalid EDID header");
    }
    if b[18] != 1 || b[19] != 4 {
        return Err("expected EDID 1.4");
    }
    if bytes.len() != (usize::from(b[126]) + 1) * 128 {
        return Err("EDID block count mismatch");
    }
    if !bytes
        .as_chunks::<128>()
        .0
        .iter()
        .all(|block| checksum(block))
    {
        return Err("invalid EDID block checksum");
    }
    let s = Source::Edid;
    let id = u16::from_be_bytes([b[8], b[9]]);
    let mut name = String::new();
    for shift in [10, 5, 0] {
        let letter = ((id >> shift) & 31) as u8;
        if !(1..=26).contains(&letter) {
            return Err("invalid manufacturer");
        }
        name.push(char::from(64 + letter))
    }
    let xy = |i: usize| {
        let low = (b[25 + i / 4] >> (6 - 2 * (i % 4))) & 3;
        f64::from(u16::from(b[27 + i]) * 4 + u16::from(low)) / 1024.
    };
    let depth = (b[20] >> 4) & 7;
    let mut c = Capabilities {
        manufacturer: Some(s.field(name)),
        product: Some(s.field(le(b, 10))),
        serial: Some(s.field(u32::from_le_bytes([b[12], b[13], b[14], b[15]]))),
        size_mm: (b[21] != 0 && b[22] != 0)
            .then(|| s.field([f64::from(b[21]) * 10., f64::from(b[22]) * 10.])),
        primaries: Some(s.field(std::array::from_fn(|i| [xy(2 * i), xy(2 * i + 1)]))),
        max_bpc: (b[20] & 128 != 0 && (1..=6).contains(&depth)).then(|| s.field(4 + depth * 2)),
        ..Default::default()
    };
    for (i, d) in b[54..126].as_chunks::<18>().0.iter().enumerate() {
        if le(d, 0) != 0 {
            c.detailed(d, s, i == 0 && b[24] & 2 != 0)?;
            continue;
        }
        let string = || {
            s.field(
                String::from_utf8_lossy(&d[5..])
                    .trim_end_matches([' ', '\n', '\0'])
                    .to_owned(),
            )
        };
        match d[3] {
            0xf7 => {
                for &((byte, bit), row) in timings::ESTABLISHED_III {
                    if d[byte] & (1 << bit) != 0 {
                        c.mode(row.into(), s, false)
                    }
                }
            }
            0xfc => c.name = Some(string()),
            0xff => c.serial_text = Some(string()),
            0xfd => {
                let limit =
                    |i: usize, bit: u8| u16::from(d[i]) + if d[4] & bit != 0 { 255 } else { 0 };
                c.limits = Some(s.field(RangeLimits {
                    vertical_hz: [limit(5, 1), limit(6, 2)],
                    horizontal_khz: [limit(7, 4), limit(8, 8)],
                    max_clock_mhz: u16::from(d[9]) * 10,
                }))
            }
            t => c.unsupported.push(s.field(t)),
        }
    }
    for &((byte, bit), row) in timings::ESTABLISHED {
        if b[byte] & (1 << bit) != 0 {
            c.mode(row.into(), s, false)
        }
    }
    for pair in b[38..54].as_chunks::<2>().0 {
        let code = u16::from_be_bytes(*pair);
        if let Some((_, row)) = timings::STANDARD.iter().find(|(k, _)| *k == code) {
            c.mode((*row).into(), s, false)
        }
    }
    for ext in bytes[128..].as_chunks::<128>().0 {
        match ext[0] {
            2 => cta::parse(&mut c, ext)?,
            0x70 => displayid::parse(&mut c, ext)?,
            t => c.unsupported.push(s.field(t)),
        }
    }
    c.modes.sort_by(|a, b| {
        b.timing
            .width
            .cmp(&a.timing.width)
            .then(b.timing.height.cmp(&a.timing.height))
            .then_with(|| b.timing.refresh_hz().total_cmp(&a.timing.refresh_hz()))
    });
    Ok(c)
}
