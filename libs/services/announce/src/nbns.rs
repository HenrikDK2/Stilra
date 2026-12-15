//! NetBIOS node status (RFC 1002 NBSTAT): ask a Windows or Samba host for its
//! own computer name over UDP 137.

const NODE_STATUS: u16 = 0x0021;
/// "*" followed by fifteen NULs, half-ASCII encoded.
const WILDCARD: &[u8; 32] = b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const WORKSTATION: u8 = 0x00;
const GROUP: u16 = 0x8000;

pub(crate) fn request(id: u16) -> Vec<u8> {
    let mut bytes = id.to_be_bytes().to_vec();
    bytes.extend([0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    bytes.push(32);
    bytes.extend(WILDCARD);
    bytes.push(0);
    bytes.extend(NODE_STATUS.to_be_bytes());
    bytes.extend([0, 1]);
    bytes
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// The computer name from a node status response to the request with `id`:
/// the first unique workstation (suffix 0x00) name, right-trimmed.
pub(crate) fn computer_name(bytes: &[u8], id: u16) -> Option<String> {
    if u16_at(bytes, 0)? != id || u16_at(bytes, 2)? & 0x8000 == 0 || u16_at(bytes, 2)? & 0xf != 0 {
        return None;
    }
    if u16_at(bytes, 6)? == 0 {
        return None;
    }
    // The answer name is a pointer (2 bytes) or the 34-byte encoded wildcard.
    let mut at = 12;
    at += match *bytes.get(at)? {
        0xc0..=0xff => 2,
        32 => 34,
        _ => return None,
    };
    if u16_at(bytes, at)? != NODE_STATUS {
        return None;
    }
    let count = *bytes.get(at + 10)? as usize;
    let entries = bytes.get(at + 11..)?;
    (0..count).find_map(|index| {
        let entry = entries.get(index * 18..index * 18 + 18)?;
        let flags = u16_at(entry, 16)?;
        if entry[15] != WORKSTATION || flags & GROUP != 0 {
            return None;
        }
        let text = std::str::from_utf8(&entry[..15]).ok()?;
        let name = text.trim_end_matches([' ', '\0']);
        (!name.is_empty() && name.is_ascii()).then(|| name.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(id: u16, names: &[(&str, u8, u16)], pointer: bool) -> Vec<u8> {
        let mut bytes = id.to_be_bytes().to_vec();
        bytes.extend([0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
        if pointer {
            bytes.extend([0xc0, 0x0c]);
        } else {
            bytes.push(32);
            bytes.extend(WILDCARD);
            bytes.push(0);
        }
        bytes.extend(NODE_STATUS.to_be_bytes());
        bytes.extend([0, 1, 0, 0, 0, 0]);
        let rdata = 1 + names.len() * 18 + 46;
        bytes.extend((rdata as u16).to_be_bytes());
        bytes.push(names.len() as u8);
        for (name, suffix, flags) in names {
            let mut padded = name.as_bytes().to_vec();
            padded.resize(15, b' ');
            bytes.extend(padded);
            bytes.push(*suffix);
            bytes.extend(flags.to_be_bytes());
        }
        bytes.extend([0; 46]);
        bytes
    }

    #[test]
    fn the_request_is_a_wildcard_node_status_query() {
        let bytes = request(0x1234);
        assert_eq!(&bytes[..4], [0x12, 0x34, 0, 0]);
        assert_eq!(bytes.len(), 50);
        assert_eq!(&bytes[12..14], [32, b'C']);
        assert_eq!(&bytes[bytes.len() - 4..], [0, 0x21, 0, 1]);
    }

    #[test]
    fn the_unique_workstation_name_is_chosen_over_group_and_service_entries() {
        let reply = response(
            9,
            &[
                ("WORKGROUP", 0x00, 0x8400),
                ("ANNS-PC", 0x20, 0x0400),
                ("ANNS-PC", 0x00, 0x0400),
            ],
            true,
        );
        assert_eq!(computer_name(&reply, 9).as_deref(), Some("ANNS-PC"));
        assert_eq!(
            computer_name(&response(9, &[("PC", 0, 0)], false), 9).as_deref(),
            Some("PC")
        );
    }

    #[test]
    fn replies_for_another_request_or_without_a_usable_name_are_ignored() {
        let reply = response(9, &[("ANNS-PC", 0, 0)], true);
        assert_eq!(computer_name(&reply, 10), None);
        assert_eq!(
            computer_name(&response(9, &[("WORKGROUP", 0, 0x8000)], true), 9),
            None
        );
        assert_eq!(
            computer_name(&response(9, &[("    ", 0, 0)], true), 9),
            None
        );
        assert_eq!(computer_name(&response(9, &[], true), 9), None);
        let mut error = reply.clone();
        error[3] = 0x83;
        assert_eq!(computer_name(&error, 9), None);
        let mut query = reply;
        query[2] = 0;
        assert_eq!(computer_name(&query, 9), None);
    }

    #[test]
    fn truncated_and_lying_counts_never_panic() {
        let reply = response(9, &[("ANNS-PC", 0, 0), ("OTHER", 0, 0)], true);
        for end in 0..=reply.len() {
            let _ = computer_name(&reply[..end], 9);
        }
        let mut lying = reply;
        let at = 12 + 2 + 10;
        lying[at] = 255;
        let _ = computer_name(&lying, 9);
        assert_eq!(computer_name(&[], 0), None);
    }
}
