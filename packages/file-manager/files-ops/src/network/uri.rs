use std::{io, net::Ipv6Addr};

pub(super) fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Enter an SMB server or share address without embedded credentials",
    )
}

fn decode(value: &str) -> io::Result<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        if bytes[cursor] == b'%' {
            let hex = value.get(cursor + 1..cursor + 3).ok_or_else(invalid)?;
            decoded.push(u8::from_str_radix(hex, 16).map_err(|_| invalid())?);
            cursor += 3;
        } else {
            decoded.push(bytes[cursor]);
            cursor += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| invalid())
}

pub(super) fn component(value: &str) -> io::Result<String> {
    let value = decode(value)?;
    if value.is_empty()
        || matches!(value.as_str(), "." | "..")
        || value.contains(['/', '\\'])
        || value.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    Ok(value)
}

pub(super) fn authority(value: &str) -> io::Result<(String, Option<u16>, bool)> {
    if value.contains('@') {
        return Err(invalid());
    }
    if value.is_empty() {
        return Ok((String::new(), None, false));
    }
    let (host, port) = if let Some(rest) = value.strip_prefix('[') {
        let (address, tail) = rest.split_once(']').ok_or_else(invalid)?;
        let address = ipv6(address)?;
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
        let host = decode(host)?;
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
        return ipv6(address).map(|address| format!("[{address}]"));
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

fn ipv6(value: &str) -> io::Result<String> {
    let (address, zone) = value
        .split_once('%')
        .map_or((value, None), |(address, zone)| {
            (
                address,
                Some(
                    zone.strip_prefix("25")
                        .filter(|zone| !zone.is_empty())
                        .unwrap_or(zone),
                ),
            )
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
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
