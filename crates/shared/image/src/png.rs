use crate::{Error, Image, dimensions, inflate};

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut v = i as u32;
        let mut n = 0;
        while n < 8 {
            v = (v >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(v & 1));
            n += 1;
        }
        table[i] = v;
        i += 1;
    }
    table
}
const CRC: [u32; 256] = crc_table();
fn word(b: &[u8]) -> Result<u32, Error> {
    Ok(u32::from_be_bytes(
        b.try_into().map_err(|_| "invalid PNG integer")?,
    ))
}

struct Header {
    w: usize,
    h: usize,
    depth: usize,
    kind: u8,
    channels: usize,
    interlace: bool,
}
impl Header {
    fn parse(b: &[u8]) -> Result<Self, Error> {
        if b.len() != 13 {
            return Err("invalid IHDR size");
        }
        let w = word(&b[..4])? as usize;
        let h = word(&b[4..8])? as usize;
        dimensions(w, h)?;
        let depth = b[8] as usize;
        let kind = b[9];
        let channels = match (kind, depth) {
            (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
            (2, 8 | 16) => 3,
            (4, 8 | 16) => 2,
            (6, 8 | 16) => 4,
            _ => return Err("invalid PNG sample format"),
        };
        if b[10] != 0 || b[11] != 0 || b[12] > 1 {
            return Err("unsupported PNG encoding");
        }
        Ok(Self {
            w,
            h,
            depth,
            kind,
            channels,
            interlace: b[12] == 1,
        })
    }
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

pub fn decode(mut data: &[u8]) -> Result<Image, Error> {
    let mut header = None;
    let (mut plte, mut trns) = (&[][..], &[][..]);
    let mut compressed = Vec::new();
    let mut ended = false;
    let mut idat = false;
    let mut after_idat = false;
    while !data.is_empty() {
        let len = word(data.get(..4).ok_or("short chunk")?)? as usize;
        let payload = data
            .get(4..)
            .and_then(|d| d.get(..len.checked_add(4)?))
            .ok_or("truncated chunk")?;
        let crc = payload
            .iter()
            .fold(!0u32, |v, b| (v >> 8) ^ CRC[((v as u8) ^ b) as usize]);
        data = &data[4 + payload.len()..];
        if word(data.get(..4).ok_or("missing CRC")?)? != !crc {
            return Err("bad PNG CRC");
        }
        data = &data[4..];
        let b = &payload[4..];
        if header.is_none() && &payload[..4] != b"IHDR" {
            return Err("missing IHDR");
        }
        if idat && &payload[..4] != b"IDAT" {
            after_idat = true;
        }
        match &payload[..4] {
            b"IHDR" if header.is_none() => header = Some(Header::parse(b)?),
            b"PLTE"
                if !idat
                    && plte.is_empty()
                    && !b.is_empty()
                    && b.len() <= 768
                    && b.len().is_multiple_of(3) =>
            {
                plte = b
            }
            b"tRNS" if !idat && trns.is_empty() && !b.is_empty() => trns = b,
            b"IDAT" if !after_idat => {
                idat = true;
                compressed.extend_from_slice(b);
            }
            b"IEND" if idat && b.is_empty() && data.is_empty() => {
                ended = true;
                break;
            }
            t if t[0] & 32 != 0 && t != b"tRNS" => (),
            _ => return Err("unexpected PNG chunk"),
        }
    }
    if !ended {
        return Err("missing IEND");
    }
    let h = header.ok_or("missing IHDR")?;
    let colors = plte.len() / 3;
    if (h.kind == 3 && (colors == 0 || colors > 1 << h.depth))
        || (!trns.is_empty()
            && !match h.kind {
                0 => trns.len() == 2,
                2 => trns.len() == 6,
                3 => trns.len() <= colors,
                _ => false,
            })
    {
        return Err("invalid PNG palette or transparency");
    }
    let passes = if h.interlace {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ][..]
    } else {
        &[(0, 0, 1, 1)][..]
    };
    let rows = passes.iter().filter_map(|&(x, y, dx, dy)| {
        let w = h.w.saturating_sub(x).div_ceil(dx);
        let n = h.h.saturating_sub(y).div_ceil(dy);
        (w > 0 && n > 0).then_some((x, y, dx, dy, w, n, (w * h.channels * h.depth).div_ceil(8)))
    });
    let size = rows
        .clone()
        .map(|(_, _, _, _, _, n, row)| n * (row + 1))
        .sum();
    let raw = inflate::decode(&compressed, size)?;
    drop(compressed);
    let mut raw = raw.as_slice();
    let mut pixels = vec![0; h.w * h.h];
    let stride = (h.channels * h.depth).div_ceil(8);
    for (x, y, dx, dy, w, n, row) in rows {
        let mut prev = vec![0; row];
        let mut line = vec![0; row];
        for j in 0..n {
            let filter = raw[0];
            line.copy_from_slice(&raw[1..=row]);
            raw = &raw[row + 1..];
            match filter {
                0 => (),
                1 => {
                    for i in stride..row {
                        line[i] = line[i].wrapping_add(line[i - stride]);
                    }
                }
                2 => {
                    for (dst, above) in line.iter_mut().zip(&prev) {
                        *dst = dst.wrapping_add(*above);
                    }
                }
                3 | 4 => {
                    for i in 0..row {
                        let (a, c) = if i >= stride {
                            (line[i - stride], prev[i - stride])
                        } else {
                            (0, 0)
                        };
                        let b = prev[i];
                        let predictor = if filter == 3 {
                            a.midpoint(b)
                        } else {
                            paeth(a, b, c)
                        };
                        line[i] = line[i].wrapping_add(predictor);
                    }
                }
                _ => return Err("invalid PNG filter"),
            }
            if h.kind == 2 && h.depth == 8 && trns.is_empty() && dx == 1 {
                let base = (y + j * dy) * h.w + x;
                for (dst, &[r, g, b]) in pixels[base..base + w]
                    .iter_mut()
                    .zip(line.as_chunks::<3>().0)
                {
                    *dst = u32::from_be_bytes([255, r, g, b]);
                }
                std::mem::swap(&mut prev, &mut line);
                continue;
            }
            for i in 0..w {
                let sample = |ch: usize| {
                    let k = i * h.channels + ch;
                    match h.depth {
                        16 => u16::from_be_bytes([line[k * 2], line[k * 2 + 1]]),
                        8 => u16::from(line[k]),
                        d => u16::from((line[k * d / 8] >> (8 - d - k * d % 8)) & ((1 << d) - 1)),
                    }
                };
                let byte = |v: u16| {
                    if h.depth == 16 {
                        u32::from(v >> 8)
                    } else {
                        u32::from(v) * 255 / ((1 << h.depth) - 1)
                    }
                };
                let key = |i: usize| u16::from_be_bytes([trns[i * 2], trns[i * 2 + 1]]);
                let v = sample(0);
                let (r, g, b, a) = match h.kind {
                    0 | 4 => {
                        let a = if h.kind == 4 {
                            byte(sample(1))
                        } else if !trns.is_empty() && v == key(0) {
                            0
                        } else {
                            255
                        };
                        (byte(v), byte(v), byte(v), a)
                    }
                    3 => {
                        let k = usize::from(v);
                        if k >= colors {
                            return Err("invalid palette index");
                        }
                        (
                            u32::from(plte[k * 3]),
                            u32::from(plte[k * 3 + 1]),
                            u32::from(plte[k * 3 + 2]),
                            u32::from(*trns.get(k).unwrap_or(&255)),
                        )
                    }
                    _ => {
                        let g = sample(1);
                        let b = sample(2);
                        let a = if h.kind == 6 {
                            byte(sample(3))
                        } else if !trns.is_empty() && v == key(0) && g == key(1) && b == key(2) {
                            0
                        } else {
                            255
                        };
                        (byte(v), byte(g), byte(b), a)
                    }
                };
                pixels[(y + j * dy) * h.w + x + i * dx] = (a << 24) | (r << 16) | (g << 8) | b;
            }
            std::mem::swap(&mut prev, &mut line);
        }
    }
    Ok(Image {
        width: h.w,
        height: h.h,
        pixels,
    })
}
