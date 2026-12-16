//! Safe parsers for the rtnetlink messages that [`super::dump_neighbors`] and
//! [`super::RouteMonitor`] return. Damaged input yields what came before it.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const NEW_LINK: u16 = 16;
const DEL_LINK: u16 = 17;
const NEW_ADDRESS: u16 = 20;
const DEL_ADDRESS: u16 = 21;
const NEW_NEIGHBOR: u16 = 28;
const HEADER: usize = 16;
const IFNAME: u16 = 3;
const NEIGHBOR_DST: u16 = 1;
const NEIGHBOR_LLADDR: u16 = 2;

pub const REACHABLE: u16 = 0x02;
pub const STALE: u16 = 0x04;
pub const DELAY: u16 = 0x08;
pub const PROBE: u16 = 0x10;

/// One resolved neighbor: interface index, address, hardware address and NUD state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Neighbor {
    pub index: u32,
    pub ip: IpAddr,
    pub mac: [u8; 6],
    pub state: u16,
}

/// A link or address change on one interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkEvent {
    pub index: u32,
    /// Present on link messages only; address messages carry just the index.
    pub name: Option<String>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Walk `(type, payload)` of each message. A short or oversized length ends
/// the walk, so a damaged buffer yields what came before it.
fn messages(bytes: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let length = u32_at(bytes, at)? as usize;
        let kind = u16_at(bytes, at + 4)?;
        let body = bytes
            .get(at + HEADER..at + length)
            .filter(|_| length >= HEADER)?;
        at += length.next_multiple_of(4);
        Some((kind, body))
    })
}

/// Walk `(type, value)` of each attribute that follows a fixed message header.
fn attributes(bytes: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let length = u16_at(bytes, at)? as usize;
        let kind = u16_at(bytes, at + 2)? & 0x3fff;
        let value = bytes.get(at + 4..at + length).filter(|_| length >= 4)?;
        at += length.next_multiple_of(4);
        Some((kind, value))
    })
}

/// `RTM_NEWNEIGH` entries with an address and a six-byte hardware address.
pub fn neighbors(bytes: &[u8]) -> Vec<Neighbor> {
    messages(bytes)
        .filter(|(kind, _)| *kind == NEW_NEIGHBOR)
        .filter_map(|(_, body)| neighbor(body))
        .collect()
}

fn neighbor(body: &[u8]) -> Option<Neighbor> {
    let (family, index, state) = (*body.first()?, u32_at(body, 4)?, u16_at(body, 8)?);
    let (mut ip, mut mac) = (None, None);
    for (kind, value) in attributes(body.get(12..)?) {
        match (kind, family) {
            (NEIGHBOR_DST, 2) => {
                ip = Some(IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(value).ok()?)))
            }
            (NEIGHBOR_DST, 10) => {
                ip = Some(IpAddr::V6(Ipv6Addr::from(
                    <[u8; 16]>::try_from(value).ok()?,
                )));
            }
            (NEIGHBOR_LLADDR, _) => mac = <[u8; 6]>::try_from(value).ok(),
            _ => {}
        }
    }
    Some(Neighbor {
        index,
        ip: ip?,
        mac: mac?,
        state,
    })
}

/// Interface and address changes, with the interface name when the message has one.
pub fn link_events(bytes: &[u8]) -> Vec<LinkEvent> {
    messages(bytes)
        .filter_map(|(kind, body)| match kind {
            NEW_LINK | DEL_LINK => {
                let index = u32_at(body, 4)?;
                let name = attributes(body.get(16..)?)
                    .find(|(kind, _)| *kind == IFNAME)
                    .and_then(|(_, value)| {
                        let text = std::str::from_utf8(value).ok()?;
                        Some(text.trim_end_matches('\0').to_owned())
                    });
                Some(LinkEvent { index, name })
            }
            NEW_ADDRESS | DEL_ADDRESS => Some(LinkEvent {
                index: u32_at(body, 4)?,
                name: None,
            }),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
