use std::{io, net::Ipv6Addr};
use stilra_file_uri::{decode_field, encode_field};

pub(super) fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Enter an SMB server or share address without embedded credentials",
    )
}

pub(super) fn component(value: &str) -> io::Result<String> {
    let value = decode_field(value).ok_or_else(invalid)?;
    if value.is_empty() || matches!(value.as_str(), "." | "..") || value.contains(['/', '\\']) {
        return Err(invalid());
    }
    Ok(value)
}

/// GVfs and plain addresses use a literal zone separator. URI input may
/// escape it as %25. Once the whole authority is decoded, never decode again.
#[derive(Clone, Copy)]
pub(super) enum Zone {
    Literal,
    Uri,
}

pub(super) fn authority(value: &str, zone: Zone) -> io::Result<(String, Option<u16>, bool)> {
    if value.contains('@') {
        return Err(invalid());
    }
    if value.is_empty() {
        return Ok((String::new(), None, false));
    }
    let (host, port) = if let Some(rest) = value.strip_prefix('[') {
        let (address, tail) = rest.split_once(']').ok_or_else(invalid)?;
        let address = ipv6(address, zone)?;
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':').ok_or_else(invalid)?)
        };
        (format!("[{address}]"), port)
    } else {
        let (host, port) = value
            .split_once(':')
            .map_or((value, None), |(h, p)| (h, Some(p)));
        let host = decode_field(host).ok_or_else(invalid)?;
        (hostname(&host)?, port)
    };
    let port = port
        .map(|value| value.parse::<u16>().map_err(|_| invalid()))
        .transpose()?;
    if port == Some(0) {
        return Err(invalid());
    }
    Ok((host, port.filter(|port| *port != 445), port.is_some()))
}

fn hostname(value: &str) -> io::Result<String> {
    // SMB browse target-uri escapes the entire server, including IPv6 brackets.
    if let Some(address) = value
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
    {
        return ipv6(address, Zone::Literal).map(|address| format!("[{address}]"));
    }
    if value.is_empty()
        || value.len() > 255
        || !value
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '.' | '-' | '_'))
    {
        return Err(invalid());
    }
    Ok(value.to_lowercase())
}

fn ipv6(value: &str, source: Zone) -> io::Result<String> {
    let (address, zone) = value
        .split_once('%')
        .map_or((value, None), |(address, zone)| {
            let zone = match source {
                Zone::Literal => zone,
                Zone::Uri => zone
                    .strip_prefix("25")
                    .filter(|s| !s.is_empty())
                    .unwrap_or(zone),
            };
            (address, Some(zone))
        });
    let address: Ipv6Addr = address.parse().map_err(|_| invalid())?;
    let Some(zone) = zone else {
        return Ok(address.to_string());
    };
    if zone.is_empty()
        || zone.len() > 64
        || !zone
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    {
        return Err(invalid());
    }
    // GVfs uses RFC 4007's bare '%' inside an IPv6 authority.
    Ok(format!("{address}%{zone}"))
}

pub(super) fn encode(value: &str) -> String {
    encode_field(value, b"")
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn literal_zone_starting_with_25_is_not_decoded_twice() {
    use super::Location;

    let plain = Location::parse("smb://[fe80::1%25eth0]:1445/docs").unwrap();
    let scoped = Location::from_address("[fe80::1%25eth0]:1445/docs").unwrap();
    assert!(!scoped.same_server(&plain));
    assert_eq!(scoped.uri(), "smb://[fe80::1%2525eth0]:1445/docs");
    assert_eq!(scoped.gvfs_uri(), "smb://[fe80::1%25eth0]:1445/docs");
    assert_eq!(Location::from_gvfs(&scoped.gvfs_uri()).unwrap(), scoped);
    assert_eq!(Location::parse(scoped.uri()).unwrap(), scoped);
    assert_eq!(
        Location::parse("smb://%5Bfe80%3A%3A1%2525eth0%5D:1445/docs").unwrap(),
        scoped
    );
    assert!(
        scoped
            .mount_fields()
            .contains(&("server", "[fe80::1%25eth0]".into()))
    );
    let parent = scoped.parent().unwrap();
    assert_eq!(
        parent.browse_target("smb://[fe80::1%25eth0]/docs").unwrap(),
        scoped
    );
    for zone in ["25", "2525", "250"] {
        let location = Location::from_address(&format!("[fe80::1%{zone}]/docs")).unwrap();
        assert_eq!(Location::parse(location.uri()).unwrap(), location);
        assert_eq!(Location::from_gvfs(&location.gvfs_uri()).unwrap(), location);
    }
}
