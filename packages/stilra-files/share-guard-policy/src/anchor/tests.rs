#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use stilra_samba_admin_api::{
    Network,
    fingerprint::{Router, Strength},
};

/// `curl -w '%{certs}'` against a router with a self-signed RSA certificate,
/// and that certificate's key as `openssl pkey -pubin -outform DER` writes it.
const CERTS: &[u8] = include_bytes!("curl-certs.txt");
const SPKI: &str = include_str!("curl-certs.spki");

const SSH: &str = "debug1: Connecting to 192.168.1.1 [192.168.1.1] port 22.\n\
debug1: Connection established.\n\
debug1: Remote protocol version 2.0, remote software version dropbear_2022.83\n\
debug1: SSH2_MSG_KEXINIT received\n\
debug1: kex: algorithm: curve25519-sha256\n\
debug1: SSH2_MSG_KEX_ECDH_REPLY received\n\
debug1: Server host key: ssh-ed25519 SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s\n\
debug1: SSH2_MSG_NEWKEYS sent\n\
debug1: SSH2_MSG_NEWKEYS received\n\
debug1: Authentications that can continue: publickey,password\n";

fn tls() -> Anchor {
    Anchor::Tls(stilra_os_api::base64::decode(SPKI).unwrap())
}

fn fingerprint(mac: u8) -> Fingerprint {
    Fingerprint {
        routers: vec![Router {
            ip: "192.168.1.1".parse().unwrap(),
            mac: Some([2, 0, 0, 0, 0, mac]),
        }],
        dhcp: "192.168.1.1".parse().ok(),
        prefixes: vec![("192.168.1.0".parse().unwrap(), 24)],
        lldp: None,
    }
}

fn entry(anchor: Option<Anchor>) -> Trusted {
    let mut entry = Trusted::new(
        Network::parse("ethernet:0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a:02:00:00:00:00:01").unwrap(),
        "Home".into(),
    );
    entry.seen = anchor.map(|a| (fingerprint(1), a));
    entry
}

#[test]
fn a_finished_tls_handshake_yields_the_certificate_key() {
    assert_eq!(
        tls_key(CERTS),
        Some(stilra_os_api::base64::decode(SPKI).unwrap())
    );
    // A refused or unfinished handshake prints no certificate.
    assert_eq!(tls_key(b""), None);
    let cut = &CERTS[..CERTS.len() - 40];
    assert_eq!(tls_key(cut), None);
    let text = String::from_utf8_lossy(CERTS).replace("MII", "MIX");
    assert_eq!(tls_key(text.as_bytes()), None);
}

/// A certificate of the attacker's own that carries the router's PEM in its
/// Netscape comment, as `curl -w '%{certs}'` prints it for a server that
/// completed TLS with the attacker's key.
const EVIL: &[u8] = include_bytes!("curl-certs-evil.txt");

#[test]
fn a_certificate_quoting_another_pem_never_yields_the_quoted_key() {
    assert_eq!(tls_key(EVIL), None);
    // Standalone marker lines inside a field do not help either.
    let text = String::from_utf8_lossy(CERTS);
    let (head, tail) = text.split_once("Version:2\n").unwrap();
    let quoted = format!(
        "{head}Comment:\n{}\n{tail}",
        text.lines()
            .skip(15)
            .take(19)
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(quoted.matches("-----BEGIN").count(), 2);
    assert_eq!(tls_key(quoted.as_bytes()), None);
    // Text after the certificate is not part of it.
    let trailing = format!("{}Comment:-----BEGIN CERTIFICATE-----\n", text);
    assert_eq!(tls_key(trailing.as_bytes()), None);
    let spliced = text.replace("-----END CERTIFICATE-----", "x-----END CERTIFICATE-----");
    assert_eq!(tls_key(spliced.as_bytes()), None);
}

#[test]
fn every_block_of_a_chain_is_a_candidate_but_only_a_pin_makes_one_proof() {
    let router = stilra_os_api::base64::decode(SPKI).unwrap();
    // The evil output quotes the router's PEM inline (never a block) and
    // carries its own certificate; a chain adds more blocks.
    assert_eq!(tls_candidates(EVIL).len(), 1);
    assert_ne!(tls_candidates(EVIL)[0], router);
    let chain = [CERTS, EVIL].concat();
    assert_eq!(tls_candidates(&chain).len(), 2);
    assert_eq!(tls_key(&chain), None);
    assert!(tls_candidates(&chain).contains(&router));
    assert!(
        tls_candidates(b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n")
            .is_empty()
    );
}

#[test]
fn the_pin_is_the_base64_sha256_of_the_key() {
    let key = stilra_os_api::base64::decode(SPKI).unwrap();
    assert_eq!(
        tls_pin(&key),
        "sha256//9lNBabuzE+D7cKrf8zoq2RO35nSHNcdxwo9biP6S9O4="
    );
}

#[test]
fn certificate_parsing_survives_every_truncation() {
    let text = std::str::from_utf8(CERTS).unwrap();
    let start = text.find("-----BEGIN CERTIFICATE-----").unwrap() + 27;
    let end = text.find("-----END CERTIFICATE-----").unwrap();
    let body: String = text[start..end].split_whitespace().collect();
    let der = stilra_os_api::base64::decode(&body).unwrap();
    assert!(public_key(&der).is_some());
    for end in 0..der.len() {
        assert_eq!(public_key(&der[..end]), None);
    }
    assert_eq!(public_key(&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff]), None);
}

#[test]
fn ssh_host_keys_count_only_after_the_key_exchange_finished() {
    let anchor = ssh_key(SSH.as_bytes()).unwrap();
    assert_eq!(
        anchor.to_string(),
        "ssh:ssh-ed25519:SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s"
    );
    let forged = SSH.replace("debug1: SSH2_MSG_NEWKEYS received\n", "");
    assert_eq!(ssh_key(forged.as_bytes()), None);
    let bad = SSH.replace("SHA256:uNiV", "MD5:uNiV");
    assert_eq!(ssh_key(bad.as_bytes()), None);
    assert_eq!(ssh_algorithms("ssh-rsa"), "rsa-sha2-512,rsa-sha2-256");
    assert_eq!(ssh_algorithms("ssh-ed25519"), "ssh-ed25519");
}

#[test]
fn a_router_that_proves_its_key_is_verified() {
    let entry = entry(Some(tls()));
    let seen = fingerprint(1);
    let proven = Some(tls());
    assert_eq!(
        verdict(&entry, &seen, true, Some(&proven)),
        Verdict::Open(Strength::Verified)
    );
    assert_eq!(verdict(&entry, &seen, true, None), Verdict::Wait);
    assert_eq!(
        Method::for_anchor(&tls()),
        Some(Method::Tls(stilra_os_api::base64::decode(SPKI).unwrap()))
    );
}

#[test]
fn another_key_closes_shares_and_a_silent_router_only_waits() {
    let entry = entry(Some(tls()));
    let seen = fingerprint(1);
    let other = Some(Anchor::Tls(vec![0x30, 0]));
    assert_eq!(
        verdict(&entry, &seen, true, Some(&other)),
        Verdict::Different
    );
    let ssh = Some(ssh_key(SSH.as_bytes()).unwrap());
    assert_eq!(verdict(&entry, &seen, true, Some(&ssh)), Verdict::Different);
    // Another TLS key, as curl's pin check reports it.
    let mismatch = Some(Anchor::Tls(Vec::new()));
    assert_eq!(
        verdict(&entry, &seen, true, Some(&mismatch)),
        Verdict::Different
    );
    // Timed out, refused or too busy to ask proves nothing: wait and retry.
    assert_eq!(verdict(&entry, &seen, true, Some(&None)), Verdict::Wait);
}

#[test]
fn routers_without_a_key_are_recognized_by_fingerprint_only() {
    let entry = entry(Some(Anchor::None));
    assert_eq!(
        verdict(&entry, &fingerprint(1), true, None),
        Verdict::Open(Strength::Recognized)
    );
    assert_eq!(Method::for_anchor(&Anchor::None), None);
    // A spoofed router address with the right profile is still another network.
    assert_eq!(
        verdict(&entry, &fingerprint(2), true, None),
        Verdict::Different
    );
    let mut resolving = fingerprint(1);
    resolving.routers[0].mac = None;
    assert_eq!(verdict(&entry, &resolving, true, None), Verdict::Wait);
    assert!(!recordable(&resolving, true));
    assert!(!recordable(&fingerprint(1), false));
}

#[test]
fn legacy_entries_are_recognized_then_recorded_and_fresh_ones_stay_closed() {
    let mut legacy = entry(None);
    legacy.pending = false;
    assert_eq!(
        verdict(&legacy, &fingerprint(1), true, None),
        Verdict::Record
    );
    assert!(recordable(&fingerprint(1), true));
    // Trusted just now: nothing opens before the router's key is recorded,
    // however the connection looks.
    let fresh = entry(None);
    assert!(fresh.pending);
    for mac in [1, 2] {
        assert_eq!(
            verdict(&fresh, &fingerprint(mac), true, None),
            Verdict::Pending
        );
    }
}

#[test]
fn an_empty_key_never_opens_a_network() {
    let empty = Anchor::Tls(Vec::new());
    let entry = entry(Some(empty.clone()));
    assert_eq!(
        verdict(&entry, &fingerprint(1), true, Some(&Some(empty))),
        Verdict::Different
    );
}
