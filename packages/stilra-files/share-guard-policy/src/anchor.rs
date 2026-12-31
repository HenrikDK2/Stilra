//! Whether a trusted local network is still the one its owner trusted: its
//! fingerprint must match and, when the router showed a key at trust time,
//! the router must prove it holds that key again. The proof is a finished TLS
//! or SSH handshake, which the router can only complete with its private key;
//! no request carries credentials. The daemon runs the handshakes; this
//! module reads their output and decides.
use stilra_samba_admin_api::{
    fingerprint::{Anchor, Compared, Fingerprint, Strength},
    trust::Trusted,
};

/// Seconds a whole TLS or SSH attempt may take, connection included.
pub const PROBE_SECS: u64 = 4;
/// Output kept from one handshake tool; real output is a few kilobytes.
pub const PROBE_OUTPUT: usize = 64 * 1024;

/// What a trusted entry means for one link right now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    Open(Strength),
    /// Saved before fingerprints, or just trusted: recognized by its profile
    /// and router address as before. The guard records the fingerprint and
    /// key now.
    Record,
    /// Trusted just now and not recorded yet: closed until the router's
    /// fingerprint and key are recorded.
    Pending,
    /// Something is not known yet, such as the router's answer: closed.
    Wait,
    /// Closed, and the owner hears that the network looks different: its
    /// fingerprint changed or its router proved another key.
    Different,
}

/// How to ask a router for its key.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Method {
    /// At trust time: HTTPS on 443, else SSH on 22.
    Any,
    /// HTTPS, proved by curl's own check of this `SubjectPublicKeyInfo`. An
    /// empty key in an answer stands for "a different key".
    Tls(Vec<u8>),
    /// SSH, limited to the pinned host key type.
    Ssh(String),
}

impl Method {
    pub fn for_anchor(anchor: &Anchor) -> Option<Self> {
        match anchor {
            Anchor::None => None,
            Anchor::Tls(key) => Some(Self::Tls(key.clone())),
            Anchor::Ssh { kind, .. } => Some(Self::Ssh(kind.clone())),
        }
    }
}

/// `proof` is the router's latest answer on this link: `None` before it
/// answered, `Some(None)` when the attempt failed (refused, timed out, no
/// slot to run in). A failure proves nothing either way: shares stay closed
/// and the attempt is repeated; only a key that differs means another network.
#[inline]
pub fn verdict(
    entry: &Trusted,
    seen: &Fingerprint,
    settled: bool,
    proof: Option<&Option<Anchor>>,
) -> Verdict {
    let Some((recorded, anchor)) = &entry.seen else {
        return if entry.pending {
            Verdict::Pending
        } else {
            Verdict::Record
        };
    };
    match recorded.compare(seen, settled) {
        Compared::Different => return Verdict::Different,
        Compared::Absent => return Verdict::Wait,
        Compared::Same => {}
    }
    match (anchor, proof) {
        // No real key is empty; such a record can never match.
        (Anchor::Tls(key), _) if key.is_empty() => Verdict::Different,
        (Anchor::None, _) => Verdict::Open(Strength::Recognized),
        (_, None | Some(None)) => Verdict::Wait,
        (pinned, Some(Some(proved))) if proved == pinned => Verdict::Open(Strength::Verified),
        _ => Verdict::Different,
    }
}

/// A fingerprint is complete enough to record once the connection settled
/// and the identifying router's hardware address is known.
#[inline]
pub fn recordable(seen: &Fingerprint, settled: bool) -> bool {
    settled && seen.routers.first().is_some_and(|r| r.mac.is_some())
}

/// One DER element and what follows it.
struct Element<'a> {
    tag: u8,
    contents: &'a [u8],
    /// Tag, length and contents.
    whole: &'a [u8],
    rest: &'a [u8],
}

fn element(bytes: &[u8]) -> Option<Element<'_>> {
    let tag = *bytes.first()?;
    let first = *bytes.get(1)?;
    let (length, header) = match first {
        0..=0x7f => (usize::from(first), 2),
        0x81..=0x83 => {
            let count = usize::from(first & 0x7f);
            let digits = bytes.get(2..2 + count)?;
            let length = digits.iter().fold(0, |n, d| n << 8 | usize::from(*d));
            (length, 2 + count)
        }
        _ => return None,
    };
    let whole = bytes.get(..header.checked_add(length)?)?;
    (tag & 0x1f != 0x1f).then_some(Element {
        tag,
        contents: &whole[header..],
        whole,
        rest: &bytes[whole.len()..],
    })
}

/// The contents of a SEQUENCE.
fn sequence(bytes: &[u8]) -> Option<&[u8]> {
    element(bytes).filter(|e| e.tag == 0x30).map(|e| e.contents)
}

/// The DER `SubjectPublicKeyInfo` of an X.509 certificate.
#[inline]
pub fn public_key(certificate: &[u8]) -> Option<&[u8]> {
    let mut fields = sequence(sequence(certificate)?)?;
    if fields.first() == Some(&0xa0) {
        fields = element(fields)?.rest;
    }
    // Serial number, signature algorithm, issuer, validity, subject.
    for tag in [0x02, 0x30, 0x30, 0x30, 0x30] {
        let found = element(fields).filter(|e| e.tag == tag)?;
        fields = found.rest;
    }
    element(fields).filter(|e| e.tag == 0x30).map(|e| e.whole)
}

/// curl's `--pinnedpubkey` value for a `SubjectPublicKeyInfo`. With it curl
/// ends the handshake unless the server holds that key (exit 90): nothing is
/// parsed from text a server could shape.
pub fn tls_pin(key: &[u8]) -> String {
    let digest = stilra_os_api::sha256::digest(key);
    format!("sha256//{}", stilra_os_api::base64::encode(&digest))
}

const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const END: &str = "-----END CERTIFICATE-----";

/// The server certificate's key from curl's `%{certs}` output, only when it
/// holds exactly one certificate: the markers once each, alone on their
/// lines, with nothing after the end marker. A key shown here is not proof;
/// verifying uses [`tls_pin`].
pub fn tls_key(output: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(output).ok()?;
    if text.matches(BEGIN).count() != 1 || text.matches(END).count() != 1 {
        return None;
    }
    let after = text.rsplit_once(END)?.1;
    if !after.trim().is_empty() {
        return None;
    }
    tls_candidates(output).into_iter().next()
}

/// Keys of every well-formed certificate block in curl's output, at most
/// [`MAX_CANDIDATES`]. Certificate fields are text a server chooses, so a
/// candidate proves nothing: the caller must make the server show it holds
/// the key (curl's pin) before trusting one.
pub fn tls_candidates(output: &[u8]) -> Vec<Vec<u8>> {
    let Ok(text) = std::str::from_utf8(output) else {
        return Vec::new();
    };
    let mut keys: Vec<Vec<u8>> = Vec::new();
    let mut body: Option<String> = None;
    for line in text.lines() {
        if line == BEGIN {
            body = Some(String::new());
        } else if line == END {
            let key = body
                .take()
                .and_then(|b| stilra_os_api::base64::decode(&b))
                .and_then(|der| Some(public_key(&der)?.to_vec()));
            // perf-ok: small bounded `keys`; linear scan beats building an index
            if let Some(key) = key.filter(|k| !keys.contains(k)) {
                keys.push(key);
            }
        } else if let Some(open) = body.as_mut() {
            if open.len() > 16 * 1024 {
                body = None;
            } else {
                open.push_str(line.trim());
            }
        }
    }
    keys.truncate(MAX_CANDIDATES);
    keys
}

/// Certificates of a chain worth trying at trust time.
pub const MAX_CANDIDATES: usize = 4;

/// The host key from `ssh -v`, only when the key exchange finished: ssh
/// sends its new keys only after the host key's signature verified.
pub fn ssh_key(output: &[u8]) -> Option<Anchor> {
    let text = String::from_utf8_lossy(output);
    let mut found = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("debug1: Server host key: ") {
            let (kind, digest) = rest.trim().split_once(' ')?;
            // perf-ok: once per host-key line; Anchor::parse is the untrusted-input validator, kept unchanged.
            found = Anchor::parse(&format!("ssh:{kind}:{digest}"));
        } else if line.starts_with("debug1: SSH2_MSG_NEWKEYS received") {
            return found;
        }
    }
    None
}

/// Host key algorithms that select the pinned key type.
pub fn ssh_algorithms(kind: &str) -> String {
    match kind {
        "ssh-rsa" => "rsa-sha2-512,rsa-sha2-256".into(),
        other => other.into(),
    }
}

#[cfg(test)]
mod tests;
