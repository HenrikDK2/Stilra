use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn name(labels: &[&str]) -> Vec<u8> {
    let mut bytes = vec![];
    for label in labels {
        bytes.push(label.len() as u8);
        bytes.extend(label.as_bytes());
    }
    bytes.push(0);
    bytes
}

fn dns_reply(request: &[u8], target: &[&str]) -> Vec<u8> {
    let mut bytes = request[..2].to_vec();
    bytes.extend([0x84, 0, 0, 1, 0, 1, 0, 0, 0, 0]);
    bytes.extend(&request[12..]);
    bytes.extend([0xc0, 12, 0, 12, 0, 1, 0, 0, 0, 120]);
    let target = name(target);
    bytes.extend((target.len() as u16).to_be_bytes());
    bytes.extend(target);
    bytes
}

fn nbns_reply(request: &[u8], computer: &str) -> Vec<u8> {
    let mut bytes = request[..2].to_vec();
    bytes.extend([
        0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0xc0, 0x0c, 0, 0x21, 0, 1, 0, 0, 0, 0, 0, 64, 1,
    ]);
    let mut padded = computer.as_bytes().to_vec();
    padded.resize(15, b' ');
    bytes.extend(padded);
    bytes.extend([0, 0x04, 0]);
    bytes.extend([0; 46]);
    bytes
}

/// A one-shot UDP responder on loopback; `reply` builds the answer from the request.
fn responder(
    reply: impl Fn(&[u8]) -> Option<Vec<u8>> + Send + 'static,
) -> (u16, Arc<AtomicUsize>, thread::JoinHandle<()>) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let port = socket.local_addr().unwrap().port();
    let seen = Arc::new(AtomicUsize::new(0));
    let counted = seen.clone();
    let handle = thread::spawn(move || {
        let mut buffer = [0u8; 1500];
        while let Ok((size, from)) = socket.recv_from(&mut buffer) {
            counted.fetch_add(1, Ordering::SeqCst);
            if let Some(bytes) = reply(&buffer[..size]) {
                let _ = socket.send_to(&bytes, from);
            }
        }
    });
    (port, seen, handle)
}

fn silent_port() -> u16 {
    // Bound and held open by nobody after this returns; the OS refuses datagrams.
    UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn lookup(ports: Ports) -> Lookup {
    Lookup {
        ports,
        timeout: Duration::from_millis(400),
    }
}

fn is_service_query(request: &[u8]) -> bool {
    request
        .windows(5)
        .any(|window| window == b"_smb\x04" || window == b"\x0c_dev")
}

fn is_smb_query(request: &[u8]) -> bool {
    request.windows(5).any(|window| window == b"_smb\x04")
}

#[test]
fn the_machines_own_label_beats_netbios_and_reverse_names() {
    let (mdns, _, _) = responder(|request| {
        Some(if is_service_query(request) {
            dns_reply(
                request,
                &["Ann's MacBook Pro", "_device-info", "_tcp", "local"],
            )
        } else {
            dns_reply(request, &["annmac", "local"])
        })
    });
    let (netbios, _, _) = responder(|request| Some(nbns_reply(request, "ANNS-PC")));
    let ports = Ports {
        netbios,
        mdns,
        llmnr: silent_port(),
    };
    assert_eq!(
        lookup(ports).name(LOCAL),
        Some(("Ann's MacBook Pro".into(), Via::Service))
    );
}

/// Ports where nobody listens, so only the sources a test replaces take any time.
fn silent() -> Ports {
    Ports {
        netbios: silent_port(),
        mdns: silent_port(),
        llmnr: silent_port(),
    }
}

/// A valid answer that names no service and no host: the lookup moves on without waiting. The
/// two service questions follow each other, so a device silent to both costs two timeouts.
const USELESS: &[&str] = &["_none"];

#[test]
fn a_device_silent_about_a_service_still_yields_its_mdns_name() {
    let (mdns, _, _) = responder(|request| {
        if is_smb_query(request) {
            Some(dns_reply(request, USELESS))
        } else if is_service_query(request) {
            None
        } else {
            Some(dns_reply(request, &["macbook", "local"]))
        }
    });
    let ports = Ports { mdns, ..silent() };
    assert_eq!(
        lookup(ports).name(LOCAL),
        Some(("macbook".into(), Via::Mdns))
    );
}

#[test]
fn netbios_alone_yields_its_own_source() {
    let (netbios, _, _) = responder(|request| Some(nbns_reply(request, "WINBOX")));
    let ports = Ports {
        netbios,
        ..silent()
    };
    assert_eq!(
        lookup(ports).name(LOCAL),
        Some(("WINBOX".into(), Via::NetBios))
    );
}

#[test]
fn mdns_alone_yields_its_own_source() {
    let (mdns, _, _) = responder(|request| {
        Some(if is_service_query(request) {
            dns_reply(request, USELESS)
        } else {
            dns_reply(request, &["macbook", "local"])
        })
    });
    let ports = Ports { mdns, ..silent() };
    assert_eq!(
        lookup(ports).name(LOCAL),
        Some(("macbook".into(), Via::Mdns))
    );
}

#[test]
fn llmnr_alone_yields_its_own_source() {
    let (llmnr, _, _) = responder(|request| Some(dns_reply(request, &["desktop"])));
    let ports = Ports { llmnr, ..silent() };
    assert_eq!(
        lookup(ports).name(LOCAL),
        Some(("desktop".into(), Via::Llmnr))
    );
}

/// The device behind the port `ports` puts into place is asked, and never to recurse.
fn never_asked_to_recurse(ports: impl FnOnce(u16) -> Ports) {
    let wrong = Arc::new(AtomicUsize::new(0));
    let seen_wrong = wrong.clone();
    let (port, seen, _) = responder(move |request| {
        seen_wrong.fetch_add(usize::from(request[2] & 1 != 0), Ordering::SeqCst);
        is_smb_query(request).then(|| dns_reply(request, USELESS))
    });
    assert_eq!(lookup(ports(port)).name(LOCAL), None);
    assert!(seen.load(Ordering::SeqCst) > 0);
    assert_eq!(wrong.load(Ordering::SeqCst), 0);
}

#[test]
fn the_device_is_never_asked_to_recurse_over_mdns() {
    never_asked_to_recurse(|mdns| Ports { mdns, ..silent() });
}

#[test]
fn the_device_is_never_asked_to_recurse_over_llmnr() {
    never_asked_to_recurse(|llmnr| Ports { llmnr, ..silent() });
}

/// `ports` hold one device that answers nonsense: no name, and no longer than the timeouts.
fn answers_nothing(ports: Ports) {
    let started = std::time::Instant::now();
    assert_eq!(lookup(ports).name(LOCAL), None);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "bounded by the timeout"
    );
}

/// The device spoofs every answer but those to the service question `honest` picks.
fn spoofs_all_but(honest: fn(&[u8]) -> bool) {
    let (mdns, _, _) = responder(move |request| {
        if honest(request) {
            return Some(dns_reply(request, USELESS));
        }
        let mut wrong = dns_reply(request, &["spoofed", "_smb", "_tcp", "local"]);
        wrong[0] ^= 0xff;
        Some(wrong)
    });
    answers_nothing(Ports { mdns, ..silent() });
}

#[test]
fn an_answer_to_another_transaction_is_ignored() {
    spoofs_all_but(is_smb_query);
}

#[test]
fn an_smb_answer_to_another_transaction_is_ignored() {
    spoofs_all_but(|request| is_service_query(request) && !is_smb_query(request));
}

#[test]
fn a_junk_netbios_answer_is_ignored() {
    let (netbios, _, _) = responder(|_| Some(vec![1, 2, 3]));
    answers_nothing(Ports {
        netbios,
        ..silent()
    });
}

#[test]
fn an_empty_llmnr_answer_is_ignored() {
    let (llmnr, _, _) = responder(|_| Some(vec![]));
    answers_nothing(Ports { llmnr, ..silent() });
}

#[test]
fn hostile_names_are_dropped_not_shown() {
    let (netbios, _, _) = responder(|request| Some(nbns_reply(request, "EVIL\u{7}PC")));
    let (llmnr, _, _) = responder(|request| Some(dns_reply(request, &["x\u{202e}y"])));
    let ports = Ports {
        netbios,
        mdns: silent_port(),
        llmnr,
    };
    assert_eq!(lookup(ports).name(LOCAL), None);
}

#[test]
fn service_names_that_are_not_instances_and_underscore_hosts_are_ignored() {
    assert_eq!(host(vec![vec!["_smb".into(), "_tcp".into()]]), None);
    assert_eq!(
        host(vec![vec![], vec!["pc".into(), "local".into()]]),
        Some("pc".into())
    );
    assert_eq!(host(vec![vec![String::new()]]), None);
}

#[test]
fn no_method_is_asked_twice_per_lookup() {
    let (netbios, seen, _) = responder(|request| Some(nbns_reply(request, "WINBOX")));
    let ports = Ports {
        netbios,
        mdns: silent_port(),
        llmnr: silent_port(),
    };
    lookup(ports).name(LOCAL);
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

#[test]
fn every_question_goes_to_the_device_and_none_to_a_resolver() {
    // A resolver may forward a private address's reverse lookup off this machine.
    assert_eq!(METHODS, [Via::Service, Via::NetBios, Via::Mdns, Via::Llmnr]);
}
