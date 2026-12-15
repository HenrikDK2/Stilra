use std::{collections::BTreeMap, net::Ipv6Addr, path::Path};

const SUBDELIMS: &[u8] = b"!$&'()*+,;=";

pub(super) struct Mount {
    pub uri: String,
    pub name: String,
    pub label: super::SmbLabel,
}

pub(super) fn from_dirname(name: &str) -> Option<Mount> {
    let attributes = name.strip_prefix("smb-share:")?;
    let mut fields = BTreeMap::new();

    // GMountSpec escapes each value before joining key/value pairs with commas.
    for attribute in attributes.split(',') {
        let (key, value) = attribute.split_once('=')?;

        if !matches!(key, "server" | "share" | "user" | "domain" | "port")
            || value.contains('=')
            || fields.insert(key, decode(value)?).is_some()
        {
            return None;
        }
    }

    let server = fields.get("server")?;
    let share = fields.get("share")?;

    if share.is_empty() || matches!(share.as_str(), "." | "..") || share.contains(['/', '\\']) {
        return None;
    }

    let mut uri = format!("smb://{}{}", userinfo(&fields)?, server_uri(server)?);

    if let Some(port) = fields.get("port") {
        if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }

        let port = port.parse::<u16>().ok().filter(|port| *port > 0)?;
        uri.push_str(&format!(":{port}"));
    }

    uri.push('/');
    uri.push_str(&encode(share, b"!$&'()*+,;=:@"));
    uri.push('/');

    Some(Mount {
        uri,
        name: format!("{share} on {server}"),
        label: super::SmbLabel {
            share: fields.remove("share")?,
            server: fields.remove("server")?,
        },
    })
}

fn userinfo(fields: &BTreeMap<&str, String>) -> Option<String> {
    let domain = fields.get("domain").filter(|value| !value.is_empty());
    let Some(user) = fields.get("user").filter(|value| !value.is_empty()) else {
        return domain.is_none().then(String::new);
    };

    if user.contains(':') || (domain.is_none() && user.contains(';')) {
        return None;
    }

    let mut result = String::new();

    if let Some(domain) = domain {
        if domain.contains([':', ';']) {
            return None;
        }

        result.push_str(&encode(domain, SUBDELIMS));
        result.push(';');
    }

    result.push_str(&encode(user, SUBDELIMS));
    result.push('@');

    Some(result)
}

fn server_uri(server: &str) -> Option<String> {
    let host = server
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(server);

    if host.contains(':') {
        let (address, zone) = host
            .split_once('%')
            .map_or((host, None), |(address, zone)| (address, Some(zone)));
        address.parse::<Ipv6Addr>().ok()?;

        // GVfs uses RFC 4007's bare '%' for an IPv6 zone in its SMB URIs.
        if zone.is_some_and(|zone| {
            zone.is_empty()
                || !zone
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
        }) {
            return None;
        }

        Some(format!("[{host}]"))
    } else if server.is_empty() || server.contains(['[', ']', '/', '\\', '@', '?', '#']) {
        None
    } else {
        Some(encode(server, SUBDELIMS))
    }
}

fn decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = bytes.get(index + 1..index + 3)?;
            let high = char::from(digits[0]).to_digit(16)?;
            let low = char::from(digits[1]).to_digit(16)?;
            decoded.push((high * 16 + low) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }

    let decoded = String::from_utf8(decoded).ok()?;

    (!decoded.chars().any(char::is_control)).then_some(decoded)
}

fn encode(value: &str, reserved: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut encoded = String::new();

    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || reserved.contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }

    encoded
}

pub(super) fn is_uri(uri: &str) -> bool {
    uri.split_once("://")
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("smb"))
}

pub(super) fn safe_userinfo(uri: &str) -> bool {
    let Some((_, rest)) = uri.split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    let Some((userinfo, _)) = authority.rsplit_once('@') else {
        return true;
    };

    decode(userinfo).is_some_and(|userinfo| !userinfo.contains(':'))
}

pub(super) fn map_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();

    if lower.contains("permission")
        || lower.contains("access denied")
        || lower.contains("authentication")
    {
        "Access to the network share was denied".into()
    } else if lower.contains("busy") {
        "The network share is busy".into()
    } else {
        "The network share operation failed".into()
    }
}

/// Resolve a GVfs SMB path even after unmount, without using the account from
/// the mount name. Reconnecting always goes through normal GVfs authentication.
pub fn smb_location(path: &Path) -> Option<crate::network::Location> {
    let runtime = stilra_os::xdg::runtime_dir()
        .filter(|root| root.is_absolute())
        .unwrap_or_else(|| format!("/run/user/{}", stilra_sys::peercred::effective_uid()).into());
    let mut parts = path.strip_prefix(runtime.join("gvfs")).ok()?.components();
    let mount = from_dirname(parts.next()?.as_os_str().to_str()?)?;
    let rest = mount.uri.strip_prefix("smb://")?;
    let (authority, share) = rest.split_once('/')?;
    let server = authority.rsplit('@').next()?;
    let tail = stilra_os::file_uri::encode_path(parts.as_path());
    crate::network::Location::parse(&format!("smb://{server}/{share}{tail}")).ok()
}
