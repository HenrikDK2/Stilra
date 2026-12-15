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

fn lookup(ports: Ports, resolvers: Vec<SocketAddr>) -> Lookup {
    Lookup {
        ports,
        resolvers,
        timeout: Duration::from_millis(400),
    }
}

fn is_service_query(request: &[u8]) -> bool {
    request
        .windows(5)
        .any(|window| window == b"_smb\x04" || window == b"\x0c_dev")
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
        lookup(ports, vec![]).name(LOCAL),
        Some(("Ann's MacBook Pro".into(), Via::Service))
    );
}

#[test]
fn each_method_alone_yields_its_own_source() {
    let (netbios, _, _) = responder(|request| Some(nbns_reply(request, "WINBOX")));
    let ports = Ports {
        netbios,
        mdns: silent_port(),
        llmnr: silent_port(),
    };
    assert_eq!(
        lookup(ports, vec![]).name(LOCAL),
        Some(("WINBOX".into(), Via::NetBios))
    );

    let (mdns, _, _) = responder(|request| {
        (!is_service_query(request)).then(|| dns_reply(request, &["macbook", "local"]))
    });
    let ports = Ports {
        netbios: silent_port(),
        mdns,
        llmnr: silent_port(),
    };
    assert_eq!(
        lookup(ports, vec![]).name(LOCAL),
        Some(("macbook".into(), Via::Mdns))
    );

    let (llmnr, _, _) = responder(|request| Some(dns_reply(request, &["desktop"])));
    let ports = Ports {
        netbios: silent_port(),
        mdns: silent_port(),
        llmnr,
    };
    assert_eq!(
        lookup(ports, vec![]).name(LOCAL),
        Some(("desktop".into(), Via::Llmnr))
    );

    let (dns, _, _) = responder(|request| Some(dns_reply(request, &["nas", "zt", "example"])));
    let ports = Ports {
        netbios: silent_port(),
        mdns: silent_port(),
        llmnr: silent_port(),
    };
    let resolver = SocketAddr::new(LOCAL, dns);
    assert_eq!(
        lookup(ports, vec![resolver]).name(LOCAL),
        Some(("nas".into(), Via::Dns))
    );
}

#[test]
fn recursion_is_requested_only_from_resolvers() {
    let wrong = Arc::new(AtomicUsize::new(0));
    let (resolver_wrong, multicast_wrong) = (wrong.clone(), wrong.clone());
    let (dns, _, _) = responder(move |request| {
        resolver_wrong.fetch_add(usize::from(request[2] & 1 != 1), Ordering::SeqCst);
        Some(dns_reply(request, &["nas"]))
    });
    let (mdns, seen, _) = responder(move |request| {
        multicast_wrong.fetch_add(usize::from(request[2] & 1 != 0), Ordering::SeqCst);
        None
    });
    let ports = Ports {
        netbios: silent_port(),
        mdns,
        llmnr: silent_port(),
    };
    let found = lookup(ports, vec![SocketAddr::new(LOCAL, dns)]).name(LOCAL);
    assert_eq!(found, Some(("nas".into(), Via::Dns)));
    assert!(seen.load(Ordering::SeqCst) > 0);
    assert_eq!(wrong.load(Ordering::SeqCst), 0);
}

#[test]
fn silence_wrong_transactions_and_junk_answer_nothing() {
    let (mdns, _, _) = responder(|request| {
        let mut wrong = dns_reply(request, &["spoofed", "local"]);
        wrong[0] ^= 0xff;
        Some(wrong)
    });
    let (netbios, _, _) = responder(|_| Some(vec![1, 2, 3]));
    let (llmnr, _, _) = responder(|_| Some(vec![]));
    let ports = Ports {
        netbios,
        mdns,
        llmnr,
    };
    let started = Moment::now();
    assert_eq!(lookup(ports, vec![]).name(LOCAL), None);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "bounded by the timeout"
    );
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
    assert_eq!(lookup(ports, vec![]).name(LOCAL), None);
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
fn only_loopback_resolvers_are_trusted_with_private_addresses() {
    let dir = std::env::temp_dir().join(format!("stilra-resolv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("resolv.conf");
    std::fs::write(
        &file,
        "# generated\nnameserver 127.0.0.53\nnameserver 8.8.8.8\nnameserver 10.0.0.1\nnameserver ::1\nnameserver 127.0.0.2\nnameserver 127.0.0.3\nnameserver junk\noptions edns0\n",
    )
    .unwrap();
    let found = loopback_resolvers(&file);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found
            .iter()
            .all(|resolver| resolver.ip().is_loopback() && resolver.port() == 53)
    );
    assert!(loopback_resolvers(&dir.join("absent")).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_method_is_asked_twice_per_lookup() {
    let (netbios, seen, _) = responder(|request| Some(nbns_reply(request, "WINBOX")));
    let ports = Ports {
        netbios,
        mdns: silent_port(),
        llmnr: silent_port(),
    };
    lookup(ports, vec![]).name(LOCAL);
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}
