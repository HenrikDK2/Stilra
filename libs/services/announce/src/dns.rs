//! Minimal DNS wire codec, shared by unicast DNS, mDNS and LLMNR (RFC 1035,
//! 6762, 4795): build one question, read PTR answers.
use std::{fmt::Write as _, net::IpAddr};

pub(crate) const PTR: u16 = 12;
const IN: u16 = 1;
const MAX_NAME: usize = 255;
const MAX_JUMPS: usize = 16;

pub(crate) struct Query {
    pub id: u16,
    pub name: String,
    pub recursion: bool,
}

pub(crate) fn reverse_name(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa")
        }
        IpAddr::V6(v6) => {
            // 32 nibbles with dots, then "ip6.arpa".
            let mut name = String::with_capacity(72);
            for byte in v6.octets().iter().rev() {
                let _ = write!(name, "{:x}.{:x}.", byte & 0xf, byte >> 4);
            }
            name + "ip6.arpa"
        }
    }
}

pub(crate) fn question(query: &Query) -> Option<Vec<u8>> {
    let mut bytes = query.id.to_be_bytes().to_vec();
    bytes.extend((if query.recursion { 0x0100u16 } else { 0 }).to_be_bytes());
    bytes.extend([0, 1, 0, 0, 0, 0, 0, 0]);
    for label in query.name.trim_end_matches('.').split('.') {
        if label.is_empty() || label.len() > 63 {
            return None;
        }
        bytes.push(label.len() as u8);
        bytes.extend(label.as_bytes());
    }
    bytes.push(0);
    bytes.extend(PTR.to_be_bytes());
    bytes.extend(IN.to_be_bytes());
    (bytes.len() <= 512).then_some(bytes)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// Decode a possibly compressed name into its labels, returning the offset
/// just past the name in the original position.
fn labels(bytes: &[u8], start: usize) -> Option<(Vec<String>, usize)> {
    let (mut at, mut end, mut jumps, mut total) = (start, None, 0, 0);
    let mut out = Vec::new();
    loop {
        let length = *bytes.get(at)? as usize;
        match length {
            0 => return Some((out, end.unwrap_or(at + 1))),
            0xc0..=0xff => {
                let target = (length & 0x3f) << 8 | *bytes.get(at + 1)? as usize;
                end.get_or_insert(at + 2);
                jumps += 1;
                // A pointer must go backwards, which also rules out loops.
                if jumps > MAX_JUMPS || target >= at {
                    return None;
                }
                at = target;
            }
            1..=63 => {
                total += length + 1;
                if total > MAX_NAME {
                    return None;
                }
                let label = bytes.get(at + 1..at + 1 + length)?;
                out.push(String::from_utf8(label.to_vec()).ok()?);
                at += 1 + length;
            }
            _ => return None,
        }
    }
}

/// Targets of PTR answers in a response to the question with `id`, as label
/// lists. Anything that is not a well-formed, non-truncated, matching answer
/// yields nothing.
pub(crate) fn ptr_targets(bytes: &[u8], id: u16) -> Vec<Vec<String>> {
    parse(bytes, id).unwrap_or_default()
}

fn parse(bytes: &[u8], id: u16) -> Option<Vec<Vec<String>>> {
    if u16_at(bytes, 0)? != id {
        return None;
    }
    let flags = u16_at(bytes, 2)?;
    // Response, no error, not truncated.
    if flags & 0x8000 == 0 || flags & 0x000f != 0 || flags & 0x0200 != 0 {
        return None;
    }
    let (questions, answers) = (u16_at(bytes, 4)?, u16_at(bytes, 6)?);
    let mut at = 12;
    for _ in 0..questions.min(8) {
        at = labels(bytes, at)?.1 + 4;
    }
    let mut targets = Vec::new();
    for _ in 0..answers.min(32) {
        let (_, next) = labels(bytes, at)?;
        let (kind, length) = (u16_at(bytes, next)?, u16_at(bytes, next + 8)? as usize);
        let data = next.checked_add(10)?;
        let end = data.checked_add(length)?;
        if end > bytes.len() {
            return None;
        }
        if kind == PTR {
            let (target, consumed) = labels(bytes, data)?;
            if consumed != end {
                return None;
            }
            targets.push(target);
        }
        at = end;
    }
    Some(targets)
}

#[cfg(test)]
mod tests;
