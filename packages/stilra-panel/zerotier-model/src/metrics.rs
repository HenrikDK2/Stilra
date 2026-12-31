//! Per-peer path and latency counters from the service's `metrics.prom`.
//!
//! The service rewrites the file every few seconds when `enableMetrics` is on
//! (default through 1.16.0, off from 1.16.1). A missing, stale or malformed
//! file is "unavailable", never "every peer is offline".
use std::{
    collections::BTreeMap,
    fmt,
    fs::File,
    io::Read,
    path::Path,
    time::{Duration, SystemTime},
};

/// The service writes every 5 s; allow several missed writes.
pub const FRESH: Duration = Duration::from_secs(30);
const LIMIT: u64 = 1 << 20;
const MAX_PEERS: usize = 4096;
/// `UINT16_MAX`: the service's "latency unknown" sample.
const UNKNOWN_SAMPLE: u64 = 65535;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Peer {
    pub alive: u32,
    pub dead: u32,
    pub latency_sum: u64,
    pub latency_count: u64,
    pub received: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    pub peers: BTreeMap<u64, Peer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    Missing,
    Stale,
    Invalid,
}

impl fmt::Display for Unavailable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("ZeroTier metrics file is missing or unreadable"),
            Self::Stale => formatter.write_str("ZeroTier metrics file is stale"),
            Self::Invalid => formatter.write_str("ZeroTier metrics file is invalid"),
        }
    }
}

impl std::error::Error for Unavailable {}

impl Peer {
    /// Mean latency of the samples taken since `earlier`, or the lifetime mean
    /// without a baseline. The unknown sentinel never counts as a latency.
    #[inline]
    pub fn latency_ms(&self, earlier: Option<&Peer>) -> Option<u32> {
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

pub fn read(path: &Path, now: SystemTime) -> Result<Metrics, Unavailable> {
    let _stall = stilra_log::StallGuard::start("zerotier-metrics", "read", 100);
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

pub fn parse(bytes: &[u8]) -> Result<Metrics, Unavailable> {
    let mut metrics = Metrics::default();
    parse_into(bytes, &mut metrics)?;
    Ok(metrics)
}

pub fn parse_into(bytes: &[u8], metrics: &mut Metrics) -> Result<(), Unavailable> {
    let text = std::str::from_utf8(bytes).map_err(|_| Unavailable::Invalid)?;
    metrics.peers.clear();
    let mut samples = 0usize;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some(Sample {
            name,
            labels,
            count,
        }) = sample(line)
        else {
            continue;
        };
        samples += 1;
        if !matches!(
            name,
            "zt_peer_path_count"
                | "zt_peer_latency_sum"
                | "zt_peer_latency_count"
                | "zt_peer_packets"
        ) {
            continue;
        }

        let Some(node) =
            label(labels, "node_id").and_then(stilra_network_api::zerotier::parse_node_id)
        else {
            continue;
        };

        if metrics.peers.len() >= MAX_PEERS && !metrics.peers.contains_key(&node) {
            return Err(Unavailable::Invalid);
        }
        let peer = metrics.peers.entry(node).or_default();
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
    (samples > 0).then_some(()).ok_or(Unavailable::Invalid)
}

/// One parsed metrics line, borrowing from the text.
struct Sample<'a> {
    name: &'a str,
    labels: &'a str,
    count: u64,
}

/// `name{labels} value [timestamp]` with a finite, non-negative value.
#[inline]
fn sample(line: &str) -> Option<Sample<'_>> {
    let bytes = line.as_bytes();
    let split = bytes.iter().position(|&b| b == b'{' || b == b' ')?;
    let (name, rest) = line.split_at(split);
    let (labels, rest) = if bytes[split] == b'{' {
        close(&rest[1..])?
    } else {
        ("", rest)
    };

    let token = rest.split_ascii_whitespace().next()?;
    let count = parse_nonneg_u64(token)?;
    Some(Sample {
        name,
        labels,
        count,
    })
}

#[inline]
fn parse_nonneg_u64(token: &str) -> Option<u64> {
    let bytes = token.as_bytes();
    if !bytes.is_empty()
        && bytes.iter().all(u8::is_ascii_digit)
        && let Ok(value) = token.parse::<u64>()
    {
        return Some(value);
    }

    let value: f64 = token.parse().ok()?;
    (value.is_finite() && value >= 0.0).then_some(value as u64)
}

/// Split at the closing brace that is outside any quoted label value.
#[inline]
fn close(body: &str) -> Option<(&str, &str)> {
    let (mut quoted, mut escaped) = (false, false);
    for (at, &b) in body.as_bytes().iter().enumerate() {
        match b {
            _ if escaped => escaped = false,
            b'\\' if quoted => escaped = true,
            b'"' => quoted = !quoted,
            b'}' if !quoted => return Some((&body[..at], &body[at + 1..])),
            _ => {}
        }
    }
    None
}

/// Value of the first label with this exact key. Quoted values are scanned
/// with their escapes, so a hostile value cannot hide or forge another label.
#[inline]
fn label<'a>(labels: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = labels;
    while let Some(at) = rest.find("=\"") {
        let name = rest[..at].trim_start_matches(',').trim();
        let value = &rest[at + 2..];
        let mut escaped = false;
        let mut end = None;
        for (index, &b) in value.as_bytes().iter().enumerate() {
            match b {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => {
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

#[cfg(test)]
mod tests;
