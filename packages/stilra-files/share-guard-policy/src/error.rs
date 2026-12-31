//! Zero-dependency typed errors for share-guard policy parsing and validation.
use std::fmt;

/// Failure when decoding or validating untrusted policy state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyError {
    /// Input is not valid UTF-8 or JSON.
    MalformedJson,
    /// Required field is missing or has the wrong type.
    MissingField(&'static str),
    /// Network prefix, IP address, or port is outside allowed bounds.
    InvalidAddress,
    /// Network interface name violates the safe identifier grammar.
    InvalidInterface,
    /// Hexadecimal network identifier is malformed.
    InvalidNetworkId,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedJson => f.write_str("malformed policy json"),
            Self::MissingField(field) => write!(f, "missing or invalid policy field: {field}"),
            Self::InvalidAddress => f.write_str("invalid address or prefix"),
            Self::InvalidInterface => f.write_str("invalid interface name"),
            Self::InvalidNetworkId => f.write_str("invalid zerotier network id"),
        }
    }
}

impl std::error::Error for PolicyError {}
