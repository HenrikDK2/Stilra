mod rows;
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

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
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
    let mut pixels = vec![0; h.w * h.h];
    let stride = (h.channels * h.depth).div_ceil(8);
    let mut passes = rows;
    let mut pass = passes.next();
    let mut row_number = 0;
    let mut pending = Vec::new();
    let mut previous = Vec::new();
    inflate::decode(&compressed, size, |mut data| {
        while !data.is_empty() {
            let (x, y, dx, dy, w, n, row) = pass.ok_or("excess PNG rows")?;
            let count = (row + 1 - pending.len()).min(data.len());
            pending.extend_from_slice(&data[..count]);
            data = &data[count..];
            if pending.len() == row + 1 {
                previous.resize(row + 1, 0);
                let filter = pending[0];
                rows::unfilter(&mut pending[1..], &previous[1..], stride, filter)?;
                let base = (y + row_number * dy) * h.w + x;
                h.write_row(
                    &mut pixels[base..base + (w - 1) * dx + 1],
                    &pending[1..],
                    dx,
                    plte,
                    trns,
                )?;
                std::mem::swap(&mut previous, &mut pending);
                pending.clear();
                row_number += 1;
                if row_number == n {
                    pass = passes.next();
                    row_number = 0;
                    previous.clear();
                }
            }
        }
        Ok(())
    })?;
    Ok(Image {
        width: h.w,
        height: h.h,
        pixels,
    })
}
