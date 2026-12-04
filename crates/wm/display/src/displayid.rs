use super::*;
const S: Source = Source::DisplayId;
#[derive(Debug)]
pub struct Luminance {
    pub full_nits: Option<f64>,
    pub peak_nits: Option<f64>,
    pub min_nits: Option<f64>,
}

#[derive(Debug)]
pub struct DynamicRange {
    pub min_hz: u8,
    pub max_hz: u16,
    pub seamless: bool,
}

fn half(b: u16) -> Option<f64> {
    let mantissa = f64::from(b & 1023);
    let exp = i32::from(b >> 10);
    match exp {
        0 => Some(mantissa * 2f64.powi(-24)),
        1..=30 => Some((1024. + mantissa) * 2f64.powi(exp - 25)),
        _ => None,
    }
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn xy(b: &[u8], i: usize, uv: bool) -> Xy {
    let x = f64::from(le(b, i) & 4095) / 4096.;
    let y = f64::from(le(b, i + 1) >> 4) / 4096.;
    if uv {
        let d = 6. * x - 16. * y + 12.;
        [9. * x / d, 4. * y / d]
    } else {
        [x, y]
    }
}

fn params(c: &mut Capabilities, b: &[u8], rev: u8, v2: bool) -> Result<(), Error> {
    if b.len() != if v2 { 29 } else { 12 } {
        return Err("invalid DisplayID parameters length");
    }
    let scale = if v2 && rev & 128 != 0 { 1. } else { 0.1 };
    if le(b, 0) != 0 && le(b, 2) != 0 {
        c.size_mm = Some(S.field([f64::from(le(b, 0)) * scale, f64::from(le(b, 2)) * scale]))
    }
    if v2 {
        c.primaries = Some(S.field(std::array::from_fn(|i| xy(b, 9 + 3 * i, b[8] & 64 != 0))));
        let l = Luminance {
            full_nits: half(le(b, 21)),
            peak_nits: half(le(b, 23)),
            min_nits: half(le(b, 25)),
        };
        c.displayid_luminance = Some(S.field(l));
        if let Some(depth) = [0, 6, 8, 10, 12, 16]
            .get(usize::from(b[27] & 7))
            .filter(|n| **n != 0)
        {
            c.max_bpc = Some(S.field(*depth))
        }
    } else {
        c.max_bpc = Some(S.field(1 + (b[11] >> 4)))
    }
    Ok(())
}

fn block(c: &mut Capabilities, tag: u8, rev: u8, b: &[u8]) -> Result<(), Error> {
    match tag {
        1 | 0x21 => params(c, b, rev, tag == 0x21)?,
        2 => {
            let &counts = b.first().ok_or("short color characteristics")?;
            let n = usize::from(counts >> 4 & 7);
            let w = usize::from(counts & 15);
            if b.len() < 1 + usize::from(n == 0) + 3 * (n + w) {
                return Err("short DisplayID chromaticity list");
            }
            if n == 3 && w > 0 {
                c.primaries =
                    Some(S.field(std::array::from_fn(|i| xy(b, 1 + 3 * i, rev & 128 != 0))))
            }
        }
        3 | 0x22 => {
            let size = 20
                + if tag == 0x22 {
                    usize::from(rev >> 4 & 7)
                } else {
                    0
                };
            if !b.len().is_multiple_of(size) {
                return Err("short DisplayID timing");
            }
            for t in b.chunks_exact(size) {
                let val = |i| u32::from(le(t, i)) + 1;
                let clock = 1 + u32::from_le_bytes([t[0], t[1], t[2], 0]);
                c.mode(
                    Timing {
                        width: val(4),
                        height: val(12),
                        hblank: val(6),
                        vblank: val(14),
                        clock_khz: clock * if tag == 3 { 10 } else { 1 },
                        interlaced: t[3] & 16 != 0,
                    },
                    S,
                    rev & 7 < 2 && t[3] & 128 != 0,
                )
            }
        }
        0x25 => {
            if b.len() != 9 {
                return Err("invalid dynamic timing range length");
            }
            let min = b[6];
            let max = u16::from(b[7])
                + if rev & 7 != 0 {
                    u16::from(b[8] & 3) * 256
                } else {
                    0
                };
            let seamless = b[8] & 128 != 0;
            c.dynamic_range = Some(S.field(DynamicRange {
                min_hz: min,
                max_hz: max,
                seamless,
            }));
            if seamless {
                c.range(S, VrrKind::DynamicTiming, min, max)?
            }
        }
        0x2b => {
            let size = 6 + usize::from(rev >> 4 & 7);
            if !b.len().is_multiple_of(size) {
                return Err("short adaptive sync descriptor");
            }
            for d in b.chunks_exact(size) {
                if d[0] >> 2 & 3 == 1 {
                    c.range(
                        S,
                        VrrKind::AdaptiveSync,
                        d[2],
                        1 + u16::from(d[3]) + u16::from(d[4] & 3) * 256,
                    )?
                }
            }
        }
        0x81 => cta::collection(c, b)?,
        _ => c.unsupported.push(S.field(tag)),
    }
    Ok(())
}

pub(super) fn parse(c: &mut Capabilities, b: &[u8; 128]) -> Result<(), Error> {
    let end = 5 + usize::from(b[2]);
    if end >= 127 {
        return Err("invalid DisplayID section length");
    }
    if !checksum(&b[1..=end]) {
        return Err("invalid DisplayID section checksum");
    }
    let mut data = &b[5..end];
    while !data.is_empty() {
        if data.iter().all(|v| *v == 0) {
            break;
        }
        let (h, rest) = data
            .split_at_checked(3)
            .ok_or("short DisplayID block header")?;
        let (body, next) = rest
            .split_at_checked(usize::from(h[2]))
            .ok_or("short DisplayID block")?;
        block(c, h[0], h[1], body)?;
        data = next;
    }
    Ok(())
}
