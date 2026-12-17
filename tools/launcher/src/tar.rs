//! A strict ustar/GNU tar reader: member names as Python `tarfile` derives them, regular files
//! and directories only; anything else, or any malformed block, is an error.

pub enum Kind {
    File,
    Directory,
    /// Links, devices, pax headers and sparse files: the caller rejects them.
    Other,
}

pub struct Member<'a> {
    pub name: Vec<u8>,
    pub kind: Kind,
    pub data: &'a [u8],
}

const BLOCK: usize = 512;

/// `tarfile.nts`: the bytes before the first NUL.
fn text(field: &[u8]) -> &[u8] {
    field
        .iter()
        .position(|byte| *byte == 0)
        .map_or(field, |end| &field[..end])
}

/// `tarfile.nti` for octal fields; base-256 values are rejected.
fn number(field: &[u8]) -> Result<usize, &'static str> {
    if field.first().is_some_and(|byte| *byte & 0x80 != 0) {
        return Err("unsupported tar number");
    }
    let digits = text(field).trim_ascii();
    if digits.is_empty() {
        return Ok(0);
    }
    if !digits.iter().all(|byte| (b'0'..=b'7').contains(byte)) {
        return Err("invalid tar header number");
    }
    let parsed = usize::from_str_radix(std::str::from_utf8(digits).unwrap_or("x"), 8);
    parsed.map_err(|_| "invalid tar header number")
}

fn checksum_ok(header: &[u8]) -> Result<bool, &'static str> {
    let stored = number(&header[148..156])?;
    let mut unsigned = 0usize;
    let mut signed = 0isize;
    for (index, byte) in header.iter().enumerate() {
        let value = if (148..156).contains(&index) {
            b' '
        } else {
            *byte
        };
        unsigned += usize::from(value);
        signed += isize::from(value as i8);
    }
    Ok(stored == unsigned || isize::try_from(stored).is_ok_and(|stored| stored == signed))
}

/// Every member of `archive`, in order; the archive must end with zero blocks only.
pub fn members(archive: &[u8]) -> Result<Vec<Member<'_>>, &'static str> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut long_name: Option<Vec<u8>> = None;
    loop {
        if at == archive.len() && long_name.is_none() {
            return Ok(out);
        }
        let header = archive.get(at..at + BLOCK).ok_or("truncated tar header")?;
        if header.iter().all(|byte| *byte == 0) {
            if long_name.is_some() || archive[at..].iter().any(|byte| *byte != 0) {
                return Err("data after the tar end marker");
            }
            return Ok(out);
        }
        if !checksum_ok(header)? {
            return Err("tar header checksum mismatch");
        }
        let size = number(&header[124..136])?;
        let start = at + BLOCK;
        let data = archive.get(start..start.checked_add(size).ok_or("tar member too large")?);
        let data = data.ok_or("truncated tar member")?;
        at = start + size.div_ceil(BLOCK) * BLOCK;
        let kind = header[156];
        if kind == b'L' {
            if long_name.is_some() {
                return Err("repeated tar long name");
            }
            long_name = Some(text(data).to_vec());
            continue;
        }
        let mut name = text(&header[..100]).to_vec();
        let directory = kind == b'5' || (kind == 0 && name.ends_with(b"/"));
        if directory {
            if size != 0 {
                return Err("tar directory with data");
            }
            while name.ends_with(b"/") {
                name.pop();
            }
        }
        let prefix = text(&header[345..500]);
        if !prefix.is_empty() && !matches!(kind, b'L' | b'K' | b'S') {
            name = [prefix, b"/", &name].concat();
        }
        if let Some(long) = long_name.take() {
            name = long;
            if directory && name.ends_with(b"/") {
                name.pop();
            }
        }
        let kind = match kind {
            _ if directory => Kind::Directory,
            b'0' | 0 | b'7' => Kind::File,
            _ => Kind::Other,
        };
        out.push(Member { name, kind, data });
    }
}

#[cfg(test)]
mod tests;
