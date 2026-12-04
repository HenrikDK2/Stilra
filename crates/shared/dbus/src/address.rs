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
};

pub(crate) fn connect(addresses: &str) -> Result<UnixStream> {
    let mut error = io::Error::new(io::ErrorKind::InvalidInput, "no usable D-Bus address");
    for address in addresses.split(';').filter_map(|s| s.strip_prefix("unix:")) {
        match socket(address).and_then(|addr| UnixStream::connect_addr(&addr)) {
            Ok(s) => return Ok(s),
            Err(e) => error = e,
        }
    }
    Err(error)
}

fn socket(params: &str) -> Result<SocketAddr> {
    let mut addr = None;
    for pair in params.split(',') {
        let (key, value) = pair.split_once('=').ok_or_else(invalid)?;
        if !matches!(key, "path" | "abstract") {
            continue;
        }
        if addr.is_some() {
            return Err(invalid());
        }
        let mut bytes = value.bytes();
        let mut decoded = Vec::new();
        while let Some(b) = bytes.next() {
            decoded.push(if b == b'%' {
                let mut hex = || {
                    bytes
                        .next()
                        .and_then(|b| (b as char).to_digit(16))
                        .ok_or_else(invalid)
                };
                (hex()? * 16 + hex()?) as u8
            } else {
                b
            })
        }
        addr = Some(if key == "path" {
            SocketAddr::from_pathname(OsStr::from_bytes(&decoded))?
        } else {
            SocketAddr::from_abstract_name(decoded)?
        })
    }
    addr.ok_or_else(invalid)
}
