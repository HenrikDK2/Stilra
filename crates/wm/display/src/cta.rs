use super::*;
const S: Source = Source::Cta;
#[derive(Debug, Default)]
pub struct Hdr {
    pub eotfs: Option<Field<u8>>,
    pub static_descriptors: Option<Field<u8>>,
    pub peak_nits: Option<Field<f64>>,
    pub frame_average_nits: Option<Field<f64>>,
    pub min_nits: Option<Field<f64>>,
}

impl Hdr {
    pub fn supports(&self, eotf: u8) -> bool {
        eotf < 8
            && self
                .eotfs
                .as_ref()
                .is_some_and(|v| v.value & (1 << eotf) != 0)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum VrrKind {
    FreeSync,
    HdmiForum,
    AdaptiveSync,
    DynamicTiming,
}

#[derive(Debug)]
pub struct Vrr {
    pub min_hz: u16,
    pub max_hz: u16,
    pub kind: VrrKind,
}

impl Capabilities {
    pub(super) fn range(
        &mut self,
        source: Source,
        kind: VrrKind,
        min: u8,
        max: u16,
    ) -> Result<(), Error> {
        if min != 0 && max != 0 {
            if u16::from(min) > max {
                return Err("inverted VRR range");
            }
            self.vrr = Some(source.field(Vrr {
                min_hz: min.into(),
                max_hz: max,
                kind,
            }))
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Colorimetry(pub u16);
impl Colorimetry {
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        [
            "xvYCC601",
            "xvYCC709",
            "sYCC601",
            "opYCC601",
            "opRGB",
            "BT2020cYCC",
            "BT2020YCC",
            "BT2020RGB",
            "",
            "",
            "",
            "",
            "",
            "",
            "ICtCp",
            "ST2113RGB (DCI-P3)",
        ]
        .into_iter()
        .enumerate()
        .filter_map(|(i, n)| (!n.is_empty() && self.0 & (1 << i) != 0).then_some(n))
    }
}

#[derive(Debug)]
pub struct VideoCapability {
    pub selectable_ycc: bool,
    pub selectable_rgb: bool,
    pub preferred_scan: u8,
    pub it_scan: u8,
    pub ce_scan: u8,
}

fn forum(c: &mut Capabilities, b: &[u8]) -> Result<(), Error> {
    if let Some(flags) = b.get(4) {
        c.allm = Some(S.field(flags & 2 != 0))
    }
    if let Some(&v) = b.get(5) {
        let hi = *b.get(6).ok_or("short HDMI Forum VRR range")?;
        c.range(
            S,
            VrrKind::HdmiForum,
            v & 63,
            u16::from(v & 192) * 4 + u16::from(hi),
        )?
    }
    Ok(())
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn block(c: &mut Capabilities, tag: u8, b: &[u8]) -> Result<(), Error> {
    match (tag, b) {
        (2, vics) => {
            for &raw in vics {
                let native = (129..=192).contains(&raw);
                let vic = if native { raw & 127 } else { raw };
                c.vics.push(S.field(vic));
                if let Some((_, row)) = timings::VICS.iter().find(|(id, _)| *id == vic) {
                    c.mode((*row).into(), S, native)
                }
            }
        }
        (3, [0x1a, 0, 0, version, _, min, max, rest @ ..]) => {
            let max = if *version >= 3 {
                let r = rest.get(6..8).ok_or("short FreeSync v3 range")?;
                le(r, 0) & 1023
            } else {
                u16::from(*max)
            };
            c.range(S, VrrKind::FreeSync, *min, max)?
        }
        (3, [0xd8, 0x5d, 0xc4, data @ ..]) => forum(c, data)?,
        (7, [0x79, _, _, data @ ..]) => forum(c, data)?,
        (7, [0, v, ..]) => {
            c.video_capability = Some(S.field(VideoCapability {
                selectable_ycc: v & 128 != 0,
                selectable_rgb: v & 64 != 0,
                preferred_scan: v >> 4 & 3,
                it_scan: v >> 2 & 3,
                ce_scan: v & 3,
            }))
        }
        (7, [5, a, b, ..]) => {
            c.colorimetry = Some(S.field(Colorimetry(u16::from_le_bytes([*a, *b]))))
        }
        (7, [6, e, d, l @ ..]) => {
            c.hdr.eotfs = Some(S.field(*e));
            c.hdr.static_descriptors = Some(S.field(*d));
            let lum = |i: usize| {
                l.get(i)
                    .filter(|v| **v != 0)
                    .map(|v| S.field(50. * 2f64.powf(f64::from(*v) / 32.)))
            };
            c.hdr.peak_nits = lum(0);
            c.hdr.frame_average_nits = lum(1);
            c.hdr.min_nits = c
                .hdr
                .peak_nits
                .as_ref()
                .zip(l.get(2).filter(|v| **v != 0))
                .map(|(peak, v)| S.field(peak.value * (f64::from(*v) / 255.).powi(2) / 100.));
        }
        (7, [0 | 5 | 6, ..]) | (7, []) => return Err("short CTA extended block"),
        (7, [ext, ..]) => c.unsupported.push(S.field(*ext)),
        _ => c.unsupported.push(S.field(tag)),
    }
    Ok(())
}

pub(super) fn collection(c: &mut Capabilities, mut data: &[u8]) -> Result<(), Error> {
    while let Some((&h, rest)) = data.split_first() {
        let (b, next) = rest
            .split_at_checked(usize::from(h & 31))
            .ok_or("truncated CTA data block")?;
        block(c, h >> 5, b)?;
        data = next
    }
    Ok(())
}

pub(super) fn parse(c: &mut Capabilities, b: &[u8; 128]) -> Result<(), Error> {
    let end = usize::from(b[2]);
    if end == 0 {
        return Ok(());
    }
    collection(
        c,
        b.get(4..end)
            .filter(|_| end <= 127)
            .ok_or("invalid CTA data offset")?,
    )?;
    for (i, d) in b[end..127].as_chunks::<18>().0.iter().enumerate() {
        if le(d, 0) == 0 {
            break;
        }
        c.detailed(d, S, i < usize::from(b[3] & 15))?
    }
    Ok(())
}
