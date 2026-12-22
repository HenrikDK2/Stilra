//! Gzip (RFC 1952) members: header, inflated body, CRC-32 and length trailer all checked.

const LIMIT: usize = 256 << 20;

/// CRC-32 (IEEE, reflected) as gzip stores it.
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = u32::try_from(index).unwrap_or(0);
        for _ in 0..8 {
            value = if value & 1 == 1 {
                0xEDB8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
        }
        *slot = value;
    }
    let mut crc = !0u32;
    for byte in data {
        crc = table[usize::from((crc as u8) ^ byte)] ^ (crc >> 8);
    }
    !crc
}

fn skip_text(data: &[u8], at: usize) -> Result<usize, &'static str> {
    let end = data
        .get(at..)
        .and_then(|rest| rest.iter().position(|byte| *byte == 0));
    end.map(|end| at + end + 1).ok_or("gzip header ends early")
}

/// Decompress every concatenated member; any malformed byte, trailing data included, fails.
pub fn gunzip(data: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    let mut at = 0;
    if data.is_empty() {
        return Err("not a gzip file");
    }
    while at < data.len() {
        let header = data.get(at..at + 10).ok_or("gzip header ends early")?;
        if header[..3] != [0x1F, 0x8B, 8] || header[3] & 0xE0 != 0 {
            return Err("not a gzip file");
        }
        let flags = header[3];
        let start = at;
        at += 10;
        if flags & 4 != 0 {
            let size = data.get(at..at + 2).ok_or("gzip header ends early")?;
            at += 2 + usize::from(u16::from_le_bytes([size[0], size[1]]));
        }
        if flags & 8 != 0 {
            at = skip_text(data, at)?;
        }
        if flags & 16 != 0 {
            at = skip_text(data, at)?;
        }
        if flags & 2 != 0 {
            let stored = data.get(at..at + 2).ok_or("gzip header ends early")?;
            let expected =
                (crc32(data.get(start..at).ok_or("gzip header ends early")?) & 0xFFFF) as u16;
            if u16::from_le_bytes([stored[0], stored[1]]) != expected {
                return Err("gzip header CRC mismatch");
            }
            at += 2;
        }
        let body = data.get(at..).ok_or("gzip header ends early")?;
        let (member, used) = crate::inflate::inflate(body, LIMIT - out.len())?;
        at += used;
        let trailer = data.get(at..at + 8).ok_or("gzip trailer missing")?;
        let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
        let size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
        if crc != crc32(&member) || size != (member.len() & 0xFFFF_FFFF) as u32 {
            return Err("gzip CRC or length mismatch");
        }
        at += 8;
        out.extend_from_slice(&member);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
