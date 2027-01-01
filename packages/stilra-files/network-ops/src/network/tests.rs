#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::{Location, Request, listing};

#[test]
fn automatic_discovery_excludes_direct_smb_locations() {
    for uri in [
        "network:///",
        "wsdd:///",
        "dns-sd://local/",
        "dns-sd://example.org/",
    ] {
        assert!(Location::parse(uri).unwrap().is_discovery(), "{uri}");
    }
    for uri in [
        "smb:///",
        "smb://nas/",
        "smb://nas/shared",
        "smb://nas/shared/child",
    ] {
        assert!(!Location::parse(uri).unwrap().is_discovery(), "{uri}");
    }
}

#[test]
fn canonical_addresses_preserve_share_paths_and_ipv6_scope() {
    for alias in ["smb:", "SMB://", "smb:///", "sMb:"] {
        assert_eq!(Location::parse(alias).unwrap().uri(), "smb:///");
    }
    let location = Location::parse("SMB://NAS.local:445/Shared%20Files/Årsrapport").unwrap();
    assert_eq!(
        location.uri(),
        "smb://nas.local/Shared%20Files/%C3%85rsrapport"
    );
    assert_eq!(location.relative_path(), Path::new("Årsrapport"));
    assert_eq!(
        location.mount_fields(),
        vec![
            ("type", "smb-share".into()),
            ("server", "nas.local".into()),
            ("share", "shared files".into()),
        ]
    );
    assert_eq!(
        location.parent().unwrap().parent().unwrap().uri(),
        "smb://nas.local/"
    );
    for input in [
        "smb://[fe80::1%eth0]:1445/docs",
        "smb://[fe80::1%25eth0]:1445/docs",
        "smb://%5Bfe80%3A%3A1%25eth0%5D:1445/docs",
    ] {
        let location = Location::parse(input).unwrap();
        assert_eq!(location.uri(), "smb://[fe80::1%eth0]:1445/docs");
        assert!(
            location
                .mount_fields()
                .contains(&("server", "[fe80::1%eth0]".into()))
        );
        assert!(location.mount_fields().contains(&("port", "1445".into())));
    }
}

#[test]
fn addresses_reject_credentials_traversal_and_ambiguous_authorities() {
    for value in [
        "smb://user:password@nas/share",
        "smb://user%40nas/share",
        "smb://nas/share/%2e%2e",
        "smb://nas/share/a%2fb",
        "smb://nas/share/a%5cb",
        "smb://nas/share/%00",
        "smb://nas/share?password=x",
        "smb://nas/share#fragment",
        "smb:/server",
        "smb:///share",
        "smb://nas:0/share",
        "smb://nas:70000/share",
        "smb://[fe80::1%25eth0%2fother]/share",
        "file:///tmp",
        "dns-sd://local/child",
        "smb://%5Bfe80%3A%3A1%25eth0%00%5D/share",
        "smb://%5Bfe80%3A%3A1%5D%40nas/share",
        "smb://%5Bfe80%3A%3A1%5D%2fother/share",
    ] {
        let error = Location::parse(value).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(!error.to_string().contains(value));
    }
}

#[test]
fn share_targets_preserve_only_an_omitted_same_server_port() {
    let current = Location::parse("smb://[fe80::1%eth0]:1445/").unwrap();
    let output = concat!(
        "share\t0\t(mountable)\tstandard::target-uri=smb://%5Bfe80%3A%3A1%25eth0%5D/inherited\n",
        "share\t0\t(mountable)\tstandard::target-uri=smb://[fe80::1%eth0]:445/default\n",
        "share\t0\t(mountable)\tstandard::target-uri=smb://[fe80::1%eth0]:2445/explicit\n",
        "share\t0\t(mountable)\tstandard::target-uri=smb://other/shared\n",
        "server\t0\t(shortcut)\tstandard::target-uri=smb://[fe80::1%eth0]/\n",
    );
    let entries = listing::parse(&current, output.as_bytes()).unwrap();
    let uris: Vec<_> = entries.iter().map(|entry| entry.location.uri()).collect();
    assert_eq!(uris.len(), 5);
    for expected in [
        "smb://[fe80::1%eth0]:1445/inherited",
        "smb://[fe80::1%eth0]/default",
        "smb://[fe80::1%eth0]:2445/explicit",
        "smb://other/shared",
        "smb://[fe80::1%eth0]/",
    ] {
        assert!(uris.contains(&expected), "missing {expected}");
    }
}

#[test]
fn gio_targets_include_wsdd_dns_sd_and_actual_share_names() {
    let output = concat!(
        "network:///dnssd-server\t0\t(shortcut)\tstandard::target-uri=smb://nas.local:445/\n",
        "network:///wsdd-server\t0\t(shortcut)\tstandard::target-uri=smb://10.7.0.2/\n",
        "network:///dnssd-root\t0\t(shortcut)\tstandard::target-uri=dns-sd://local/\n",
        "network:///wsdd-root\t0\t(shortcut)\tstandard::target-uri=wsdd:///\n",
        "smb://nas/._Shared%20Files\t0\t(mountable)\tstandard::target-uri=smb://nas/Shared%20Files\n",
        "network:///duplicate\t0\t(shortcut)\tstandard::target-uri=smb://nas.local/\n",
        "network:///unsupported\t0\t(shortcut)\tstandard::target-uri=ftp://nas/\n",
        "network:///credentials\t0\t(shortcut)\tstandard::target-uri=smb://user:secret@nas/\n",
    );
    let entries = listing::parse(&Location::root(), output.as_bytes()).unwrap();
    assert_eq!(entries.len(), 5);
    assert!(
        entries
            .iter()
            .any(|entry| entry.name == "Shared Files" && entry.location.is_share())
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.location.uri() == "dns-sd://local/")
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.location.uri() == "wsdd:///")
    );
}

fn request(uri: &str) -> Request {
    Request {
        location: Location::parse(uri).unwrap(),
        stop: Arc::new(AtomicBool::new(false)),
    }
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/network-gio")
}

#[test]
fn gio_receives_literal_argument_vector_and_hides_failed_output() {
    let entries = listing::list_with(&fixture(), &request("network:///")).unwrap();
    let uris: Vec<_> = entries.iter().map(|entry| entry.location.uri()).collect();
    assert_eq!(uris, ["smb://192.0.2.45/", "smb://nas.local/"]);
    let error = listing::list_with(&fixture(), &request("smb://failed/")).unwrap_err();
    assert_eq!(error.to_string(), "Could not browse this network location");
    let error = listing::list_with(&fixture(), &request("smb://oversized/")).unwrap_err();
    assert_eq!(error.to_string(), "The network returned too many entries");
}

#[test]
fn discovery_cancels_before_spawn_and_while_child_is_running() {
    let request = request("smb://slow/");
    request.stop.store(true, Ordering::Relaxed);
    let error = listing::list_with(Path::new("/missing/network-gio"), &request).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    request.stop.store(false, Ordering::Relaxed);
    let start = Instant::now();
    let error = thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(100));
            request.stop.store(true, Ordering::Relaxed);
        });
        listing::list_with(&fixture(), &request).unwrap_err()
    });
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn matching_smb_mounts_respects_servers_ports_and_share_boundaries() {
    let saved = Location::parse("smb://NAS:445/Music/Albums").unwrap();
    let server = Location::parse("smb://nas/").unwrap();
    assert!(server.same_server(&saved));
    assert!(!server.same_share(&saved));
    assert!(saved.same_share(&Location::parse("smb://nas/music").unwrap()));
    assert!(!saved.same_share(&Location::parse("smb://nas/music2").unwrap()));
    for uri in [
        "smb://nas:1445/music",
        "smb://other/music",
        "dns-sd://nas/",
        "smb:///",
    ] {
        let other = Location::parse(uri).unwrap();
        assert!(!saved.same_server(&other));
        assert!(!saved.same_share(&other));
    }
}

#[test]
fn discovery_keeps_remote_ads_when_primary_fails_and_honors_cancellation() {
    let services = listing::parse(
        &Location::parse("dns-sd://local/").unwrap(),
        concat!(
            "service\t0\t(shortcut)\tstandard::target-uri=smb://peer.local:445/\n",
            "local\t0\t(shortcut)\tstandard::target-uri=smb://[::1]/\n",
            "root\t0\t(shortcut)\tstandard::target-uri=network:///\n"
        )
        .as_bytes(),
    );
    let failed = || Err(io::Error::other("not available"));
    let local = super::local::Local::default();
    let entries = super::discovery::merge(failed(), [failed(), services], &local).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].location.uri(), "smb://peer.local/");
    assert!(super::discovery::merge(failed(), [failed(), failed()], &local).is_err());
    let pending = super::discovery::merge(failed(), [Ok(Vec::new()), failed()], &local).unwrap();
    assert!(pending.is_empty());
    let root = request("network:///");
    root.stop.store(true, Ordering::Relaxed);
    let error = listing::list_with(&fixture(), &root).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
}

#[test]
fn editor_accepts_literal_paths_and_preserves_smb_uri_escaping() {
    for (input, uri) in [
        ("studio.local", "smb://studio.local/"),
        ("192.0.2.45", "smb://192.0.2.45/"),
        (
            "NAS:1445/Team Docs/Plans",
            "smb://nas:1445/Team%20Docs/Plans",
        ),
        ("//NAS:445/100%/#one", "smb://nas/100%25/%23one"),
        (
            r"\\NAS\Team Docs\file%20name",
            "smb://nas/Team%20Docs/file%2520name",
        ),
        ("[2001:db8::1]:1445/share", "smb://[2001:db8::1]:1445/share"),
        ("SMB://Studio/docs%20here", "smb://studio/docs%20here"),
    ] {
        let target = Location::from_address(input).unwrap();
        assert_eq!(target.uri(), uri);
        assert_eq!(Location::parse(uri).unwrap(), target);
    }
    assert!(Location::parse("nas/share").is_err());
}

#[test]
fn editor_rejects_missing_hosts_credentials_and_unsafe_components() {
    for value in [
        "",
        "network:///",
        "smb:///",
        "smb:///folder",
        "smb://192.0.2.999",
        "192.0.2.999/share",
        "/share",
        "///share",
        "nas:0/docs",
        "nas:65536",
        "nas/../secret",
        "nas/./docs",
        "smb://nas/%2e%2e",
        r"\\nas\..\docs",
        "user:secret@nas/docs",
        r"\\user:secret@nas\docs",
        "smb://user@nas/docs",
        "user%40nas/docs",
        "nas/docs\n",
        "https://nas/share",
        r"C:\docs",
    ] {
        assert!(Location::from_address(value).is_err(), "{value}");
    }
}

#[test]
fn literal_share_names_keep_percent_marks_and_address_identity() {
    let literal = "Ö %2F?#";
    let share = Location::smb_share("[::1]:1445", literal).unwrap();
    assert_eq!(share.uri(), "smb://[::1]:1445/%C3%96%20%252F%3F%23");
    assert_eq!(share.label(), literal);
    assert_eq!(share.smb_authority(), Some("[::1]:1445"));
    assert_eq!(
        Location::smb_share("NAS:445", "a").unwrap().smb_authority(),
        Some("nas")
    );
    assert_eq!(Location::root().smb_authority(), None);
    assert_eq!(Location::parse("smb:///").unwrap().smb_authority(), None);
    for name in ["", ".", "..", "a/b", r"a\b", "a\n"] {
        assert!(Location::smb_share("nas", name).is_err());
    }
    for host in ["", "nas/share", "user@nas"] {
        assert!(Location::smb_share(host, "a").is_err());
    }
}
