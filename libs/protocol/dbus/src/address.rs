//! D-Bus server address parsing for the `unix:` transport.
//!
//! An address list looks like `unix:path=/run/bus;unix:abstract=name,guid=...`.
//! Entries are separated by `;`, key/value pairs by `,`, and values may contain
//! `%XX` escapes for arbitrary bytes.

use crate::invalid;
use std::{
    ffi::OsStr,
    io::{self, Result},
    os::{
        linux::net::SocketAddrExt,
        unix::{
            ffi::OsStrExt,
            net::{SocketAddr, UnixStream},
        },
    },
    path::PathBuf,
};

const ADDRESS_SEPARATOR: char = ';';
const PAIR_SEPARATOR: char = ',';
const KEY_VALUE_SEPARATOR: char = '=';
const UNIX_TRANSPORT_PREFIX: &str = "unix:";
const ESCAPE_BYTE: u8 = b'%';
const HEX_RADIX: u32 = 16;

/// Where a `unix:` address points: a filesystem path or a Linux abstract name.
#[derive(Clone, Copy)]
enum SocketKind {
    Path,
    Abstract,
}

impl SocketKind {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "path" => Some(Self::Path),
            "abstract" => Some(Self::Abstract),
            _ => None,
        }
    }
}

/// Connect to the first reachable `unix:` entry of a D-Bus address list.
///
/// Non-`unix:` entries are skipped. When every entry fails, the error of the
/// last attempted entry is returned.
pub(crate) fn connect(addresses: &str) -> Result<UnixStream> {
    let mut last_error = io::Error::new(io::ErrorKind::InvalidInput, "no usable D-Bus address");

    let unix_addresses = addresses
        .split(ADDRESS_SEPARATOR)
        .filter_map(|entry| entry.strip_prefix(UNIX_TRANSPORT_PREFIX));

    for parameters in unix_addresses {
        let attempt = parse_unix_address(parameters)
            .and_then(|socket_address| UnixStream::connect_addr(&socket_address));

        match attempt {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = error,
        }
    }

    Err(last_error)
}

pub(crate) fn socket_paths(addresses: &str) -> impl Iterator<Item = PathBuf> + '_ {
    addresses
        .split(ADDRESS_SEPARATOR)
        .filter_map(|entry| parse_unix_address(entry.strip_prefix(UNIX_TRANSPORT_PREFIX)?).ok())
        .filter_map(|address| address.as_pathname().map(PathBuf::from))
}

/// Parse the comma-separated parameters of one `unix:` address.
///
/// Exactly one `path` or `abstract` key must be present. Other keys such as
/// `guid` are ignored.
fn parse_unix_address(parameters: &str) -> Result<SocketAddr> {
    let mut socket_address = None;

    for pair in parameters.split(PAIR_SEPARATOR) {
        let (key, value) = pair.split_once(KEY_VALUE_SEPARATOR).ok_or_else(invalid)?;

        let Some(kind) = SocketKind::from_key(key) else {
            continue;
        };

        if socket_address.is_some() {
            return Err(invalid());
        }

        let decoded = decode_percent(value)?;
        socket_address = Some(socket_address_from(kind, decoded)?);
    }

    socket_address.ok_or_else(invalid)
}

fn socket_address_from(kind: SocketKind, name: Vec<u8>) -> Result<SocketAddr> {
    match kind {
        SocketKind::Path => SocketAddr::from_pathname(OsStr::from_bytes(&name)),
        SocketKind::Abstract => SocketAddr::from_abstract_name(name),
    }
}

/// Decode `%XX` escapes in an address value into raw bytes.
///
/// Bytes other than `%` pass through unchanged. A `%` must be followed by two
/// hexadecimal digits.
fn decode_percent(value: &str) -> Result<Vec<u8>> {
    let mut bytes = value.bytes();
    let mut decoded = Vec::new();

    while let Some(byte) = bytes.next() {
        if byte != ESCAPE_BYTE {
            decoded.push(byte);
            continue;
        }

        let high = next_hex_digit(&mut bytes)?;
        let low = next_hex_digit(&mut bytes)?;
        decoded.push((high * HEX_RADIX + low) as u8);
    }

    Ok(decoded)
}

fn next_hex_digit(bytes: &mut impl Iterator<Item = u8>) -> Result<u32> {
    bytes
        .next()
        .and_then(|byte| (byte as char).to_digit(HEX_RADIX))
        .ok_or_else(invalid)
}
