use std::fmt::Write as _;
use std::{io, path::PathBuf};

use super::uri::{self, Zone};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scheme {
    Network,
    Smb,
    Wsdd,
    DnsSd,
}

/// A validated, credential-free browse or share URI. Decoded path components
/// cannot contain separators, controls or traversal components.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    scheme: Scheme,
    host: String,
    port: Option<u16>,
    parts: Vec<String>,
    uri: String,
}

impl Location {
    pub fn root() -> Self {
        Self::new(Scheme::Network, String::new(), None, Vec::new())
    }

    pub fn parse(value: &str) -> io::Result<Self> {
        Self::parsed(value, Zone::Uri).map(|(location, _)| location)
    }

    /// Build a URI from one literal share name, including any '%' and query markers.
    pub fn smb_share(host: &str, name: &str) -> io::Result<Self> {
        if host.is_empty() || host.contains('/') || name.is_empty() {
            return Err(uri::invalid());
        }
        Self::parse(&format!("smb://{host}/{}", uri::encode(name)))
    }

    /// The address editor also accepts plain hosts and literal SMB paths.
    /// Keep discovery, saved URIs and Ctrl+L on the strict URI parser.
    pub fn from_address(value: &str) -> io::Result<Self> {
        if value.len() > 8192 || value.chars().any(char::is_control) {
            return Err(uri::invalid());
        }
        let value = value.trim();
        let valid_host = |host: &str| {
            !matches!(host, "" | "." | "..")
                && (!host.contains('.')
                    || !host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                    || host.parse::<std::net::Ipv4Addr>().is_ok())
        };
        if value.contains("://") {
            let location = Self::parse(value)?;
            return location
                .smb_host()
                .is_some_and(valid_host)
                .then_some(location)
                .ok_or_else(uri::invalid);
        }

        let (path, separator) = if let Some(path) = value.strip_prefix(r"\\") {
            (path, '\\')
        } else {
            (value.strip_prefix("//").unwrap_or(value), '/')
        };
        let mut parts = path.split(separator);
        let authority = parts.next().ok_or_else(uri::invalid)?;
        let (host, port, _) = uri::authority(authority, Zone::Literal)?;
        if !valid_host(&host) {
            return Err(uri::invalid());
        }

        let mut folders = Vec::new();
        for part in parts.filter(|part| !part.is_empty()) {
            if matches!(part, "." | "..") || part.contains(['/', '\\', ':']) {
                return Err(uri::invalid());
            }
            folders.push(part.to_owned());
        }
        let location = Self::new(Scheme::Smb, host, port, folders);
        if location.uri.len() > 8192 {
            return Err(uri::invalid());
        }
        Ok(location)
    }

    pub(crate) fn from_gvfs(value: &str) -> io::Result<Self> {
        Self::parsed(value, Zone::Literal).map(|(location, _)| location)
    }

    fn parsed(value: &str, source: Zone) -> io::Result<(Self, bool)> {
        let value = value.trim();
        if value.len() > 8192 || value.chars().any(char::is_control) {
            return Err(uri::invalid());
        }
        let (scheme, rest) = value.split_once(':').ok_or_else(uri::invalid)?;
        let scheme = [
            ("network", Scheme::Network),
            ("smb", Scheme::Smb),
            ("wsdd", Scheme::Wsdd),
            ("dns-sd", Scheme::DnsSd),
        ]
        .into_iter()
        .find_map(|(name, kind)| scheme.eq_ignore_ascii_case(name).then_some(kind))
        .ok_or_else(uri::invalid)?;
        if rest.contains(['?', '#', '\\']) || (!rest.is_empty() && !rest.starts_with('/')) {
            return Err(uri::invalid());
        }
        let rest = rest.strip_prefix("//").unwrap_or(rest);
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (host, port, explicit_port) = uri::authority(authority, source)?;
        let parts = path
            .split('/')
            .filter(|part| !part.is_empty())
            .map(uri::component)
            .collect::<io::Result<Vec<_>>>()?;
        match scheme {
            Scheme::Smb if host.is_empty() && !parts.is_empty() => {
                return Err(uri::invalid());
            }
            Scheme::Network | Scheme::Wsdd
                if !host.is_empty() || port.is_some() || !parts.is_empty() =>
            {
                return Err(uri::invalid());
            }
            Scheme::DnsSd if host.is_empty() || port.is_some() || !parts.is_empty() => {
                return Err(uri::invalid());
            }
            _ => {}
        }
        Ok((Self::new(scheme, host, port, parts), explicit_port))
    }

    pub(super) fn browse_target(&self, value: &str) -> io::Result<Self> {
        let (target, explicit_port) = Self::parsed(value, Zone::Literal)?;
        // GVfs's share target-uri omits the browse server's nondefault port.
        if self.scheme == Scheme::Smb
            && self.port.is_some()
            && target.is_share()
            && target.host == self.host
            && !explicit_port
        {
            return Ok(Self::new(
                target.scheme,
                target.host,
                self.port,
                target.parts,
            ));
        }
        Ok(target)
    }

    fn new(scheme: Scheme, host: String, port: Option<u16>, parts: Vec<String>) -> Self {
        let protocol = match scheme {
            Scheme::Network => "network",
            Scheme::Smb => "smb",
            Scheme::Wsdd => "wsdd",
            Scheme::DnsSd => "dns-sd",
        };
        let mut uri = format!("{protocol}://{host}");
        // Preserve the established raw GVfs form unless it could also be
        // read as an escaped delimiter followed by a different zone.
        if host.contains("%25") {
            uri = uri.replacen("%25", "%2525", 1);
        }

        if let Some(port) = port
            && let Err(err) = write!(uri, ":{port}")
        {
            stilra_log::debug!(
                "files-network",
                error = err,
                "failed formatting port into URI"
            );
        }
        uri.push('/');
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                uri.push('/');
            }

            uri.push_str(&uri::encode(part));
        }
        Self {
            scheme,
            host,
            port,
            parts,
            uri,
        }
    }

    pub(super) fn gvfs_uri(&self) -> std::borrow::Cow<'_, str> {
        if self.host.contains("%25") {
            self.uri.replacen("%2525", "%25", 1).into()
        } else {
            self.uri.as_str().into()
        }
    }

    pub fn uri(&self) -> &str {
        &self.uri
    }

    pub fn label(&self) -> String {
        if let Some(part) = self.parts.last() {
            return part.clone();
        }
        match self.scheme {
            Scheme::Network => "Network".into(),
            Scheme::Wsdd => "Windows discovery".into(),
            Scheme::DnsSd => format!("Devices in {}", self.host),
            Scheme::Smb if self.host.is_empty() => "Windows Network".into(),
            Scheme::Smb => self.host.clone(),
        }
    }

    /// Normalized SMB host and optional non-default port for display.
    pub fn smb_authority(&self) -> Option<&str> {
        self.smb_host()?;
        self.uri
            .strip_prefix("smb://")?
            .split_once('/')
            .map(|(authority, _)| authority)
    }

    pub(super) fn smb_host(&self) -> Option<&str> {
        (self.scheme == Scheme::Smb && !self.host.is_empty()).then_some(&self.host)
    }

    /// Compare normalized SMB endpoints, including non-default ports.
    pub fn same_server(&self, other: &Self) -> bool {
        self.smb_host().is_some() && self.smb_host() == other.smb_host() && self.port == other.port
    }

    /// The mount identifies the first path component, regardless of subfolder.
    pub fn same_share(&self, other: &Self) -> bool {
        self.same_server(other)
            && self
                .parts
                .first()
                .zip(other.parts.first())
                // perf-ok: Unicode to_lowercase has no allocation-free equivalent; the exact match runs first.
                .is_some_and(|(a, b)| a == b || a.to_lowercase() == b.to_lowercase())
    }

    pub fn is_share(&self) -> bool {
        self.scheme == Scheme::Smb && !self.host.is_empty() && !self.parts.is_empty()
    }

    /// Includes the explicit Windows Network root, which does not auto-refresh.
    pub fn lists_servers(&self) -> bool {
        self.is_discovery() || self.uri() == "smb:///"
    }

    /// Discovery roots can receive advertised services after their first listing.
    pub fn is_discovery(&self) -> bool {
        matches!(self.scheme, Scheme::Network | Scheme::Wsdd | Scheme::DnsSd)
    }

    pub(super) fn kind(&self) -> &'static str {
        match self.scheme {
            Scheme::Network => "network",
            Scheme::Wsdd => "wsdd",
            Scheme::DnsSd => "dns-sd",
            Scheme::Smb if self.host.is_empty() => "smb-network",
            Scheme::Smb if self.parts.is_empty() => "smb-server",
            Scheme::Smb => "smb-share",
        }
    }

    pub fn parent(&self) -> Option<Self> {
        if self.scheme == Scheme::Network {
            return None;
        }
        if self.parts.is_empty() {
            return Some(Self::root());
        }
        let mut parts = self.parts.clone();
        parts.pop();
        Some(Self::new(self.scheme, self.host.clone(), self.port, parts))
    }

    /// GVfs mount-spec fields, without credentials or a dependency on D-Bus.
    pub fn mount_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = vec![("type", self.kind().into())];
        if !self.host.is_empty() {
            let key = if self.scheme == Scheme::DnsSd {
                "host"
            } else {
                "server"
            };
            fields.push((key, self.host.clone()));
        }
        if self.is_share() {
            fields.push(("share", self.parts[0].to_lowercase()));
        }
        if let Some(port) = self.port {
            fields.push(("port", port.to_string()));
        }
        fields
    }

    /// Path within the mount, never an absolute local path.
    pub fn relative_path(&self) -> PathBuf {
        let skip = usize::from(self.is_share());
        self.parts.iter().skip(skip).collect()
    }
}
