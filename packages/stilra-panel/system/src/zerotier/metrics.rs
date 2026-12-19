//! Per-peer path and latency counters from the service's `metrics.prom`.
//!
//! The service rewrites the file every few seconds when `enableMetrics` is on
//! (default through 1.16.0, off from 1.16.1). A missing, stale or malformed
//! file is "unavailable", never "every peer is offline".
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::Path,
    time::{Duration, SystemTime},
};

/// The service writes every 5 s; allow several missed writes.
pub(super) const FRESH: Duration = Duration::from_secs(30);
const LIMIT: u64 = 1 << 20;
const MAX_PEERS: usize = 4096;
/// `UINT16_MAX`: the service's "latency unknown" sample.
const UNKNOWN_SAMPLE: u64 = 65535;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Peer {
    pub alive: u32,
    pub dead: u32,
    pub latency_sum: u64,
    pub latency_count: u64,
    pub received: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Metrics {
    pub peers: BTreeMap<u64, Peer>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unavailable {
    Missing,
    Stale,
    Invalid,
}

impl Peer {
    /// Mean latency of the samples taken since `earlier`, or the lifetime mean
    /// without a baseline. The unknown sentinel never counts as a latency.
    pub(super) fn latency_ms(&self, earlier: Option<&Peer>) -> Option<u32> {
        let (sum, count) = match earlier {
            Some(old) if self.latency_count > old.latency_count => (
                self.latency_sum.checked_sub(old.latency_sum)?,
                self.latency_count - old.latency_count,
            ),
            Some(_) => return None,
            None => (self.latency_sum, self.latency_count),
        };
        if count == 0 || sum / count >= UNKNOWN_SAMPLE {
            return None;
        }
        u32::try_from(sum / count).ok()
    }
}

pub(super) fn read(path: &Path, now: SystemTime) -> Result<Metrics, Unavailable> {
    let file = File::open(path).map_err(|_| Unavailable::Missing)?;
    let modified = file
        .metadata()
        .and_then(|meta| meta.modified())
        .map_err(|_| Unavailable::Missing)?;
    // A clock set back counts as fresh; only a clearly old file is stale.
    if now.duration_since(modified).is_ok_and(|age| age > FRESH) {
        return Err(Unavailable::Stale);
    }
    let mut bytes = Vec::new();
    let size = file
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Unavailable::Missing)?;
    if size as u64 > LIMIT {
        return Err(Unavailable::Invalid);
    }
    parse(&bytes)
}

pub(super) fn parse(bytes: &[u8]) -> Result<Metrics, Unavailable> {
    let text = std::str::from_utf8(bytes).map_err(|_| Unavailable::Invalid)?;
    let mut metrics = Metrics::default();
    let mut samples = 0;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, labels, value)) = sample(line) else {
            continue;
        };
        samples += 1;
        let Some(node) = label(labels, "node_id").and_then(node) else {
            continue;
        };
        if !matches!(
            name,
            "zt_peer_path_count"
                | "zt_peer_latency_sum"
                | "zt_peer_latency_count"
                | "zt_peer_packets"
        ) {
            continue;
        }
        if !metrics.peers.contains_key(&node) && metrics.peers.len() >= MAX_PEERS {
            return Err(Unavailable::Invalid);
        }
        let peer = metrics.peers.entry(node).or_default();
        let count = value as u64;
        match name {
            "zt_peer_path_count" => match label(labels, "status") {
                Some("alive" | "active") => peer.alive = u32::try_from(count).unwrap_or(u32::MAX),
                Some("dead" | "inactive" | "expired") => {
                    peer.dead = u32::try_from(count).unwrap_or(u32::MAX)
                }
                _ => {}
            },
            "zt_peer_latency_sum" => peer.latency_sum = count,
            "zt_peer_latency_count" => peer.latency_count = count,
            _ if label(labels, "direction") == Some("rx") => peer.received = count,
            _ => {}
        }
    }
    // Text with no samples at all is not a metrics file.
    (samples > 0).then_some(metrics).ok_or(Unavailable::Invalid)
}

/// `name{labels} value [timestamp]` with a finite, non-negative value.
fn sample(line: &str) -> Option<(&str, &str, f64)> {
    let (name, rest) = line.split_at(line.find(['{', ' '])?);
    let (labels, rest) = match rest.strip_prefix('{') {
        Some(body) => close(body)?,
        None => ("", rest),
    };
    let value: f64 = rest.split_whitespace().next()?.parse().ok()?;
    (value.is_finite() && value >= 0.0).then_some((name, labels, value))
}

/// Split at the closing brace that is outside any quoted label value.
fn close(body: &str) -> Option<(&str, &str)> {
    let (mut quoted, mut escaped) = (false, false);
    for (at, c) in body.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '}' if !quoted => return Some((&body[..at], &body[at + 1..])),
            _ => {}
        }
    }
    None
}

/// Value of the first label with this exact key. Quoted values are scanned
/// with their escapes, so a hostile value cannot hide or forge another label.
fn label<'a>(labels: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = labels;
    while let Some(at) = rest.find("=\"") {
        let name = rest[..at].trim_start_matches(',').trim();
        let value = &rest[at + 2..];
        let (mut escaped, mut end) = (false, None);
        for (index, c) in value.char_indices() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => {
                    end = Some(index);
                    break;
                }
                _ => {}
            }
        }
        let end = end?;
        if name == key {
            return Some(&value[..end]);
        }
        rest = &value[end + 1..];
    }
    None
}

fn node(text: &str) -> Option<u64> {
    (text.len() == 10 && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u64::from_str_radix(text, 16).ok())?
}

#[cfg(test)]
mod tests;
