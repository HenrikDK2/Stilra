use super::{
    ALLOW_INTERACTION, REQUEST_NEW, Secrets,
    profile::{Field, NOT_SAVED, string},
};

use std::{
    io::{self, Read, Seek, Write},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Child, Command, Stdio},
};

use stilra_dbus::Value;
use stilra_desktop::ini;
use stilra_keyfile::Line;

pub(super) const SERVICE: &str = "org.freedesktop.NetworkManager.openvpn";
pub(super) const RESPONSE: &str = "challenge-response";
const HIDDEN: &str = "x-dynamic-challenge:challenge-response";
const VISIBLE: &str = "x-dynamic-challenge-echo:challenge-response";
const OUTPUT_LIMIT: usize = 64 * 1024;
const UI: &str = "VPN Plugin UI";

pub(super) struct OpenVpn {
    pub data: Secrets,
}

pub(super) struct Dialog {
    child: Child,
    output: UnixStream,
    bytes: Vec<u8>,
}

pub(super) struct Fields {
    pub required: Vec<Field>,
    pub values: Secrets,
    pub challenge: Option<String>,
}

impl OpenVpn {
    pub fn start(
        mut self,
        uuid: &str,
        name: &str,
        hints: &[Value],
        values: &Secrets,
        flags: u32,
    ) -> io::Result<Dialog> {
        let mut input = stilra_sys::memory::anonymous_file()?;

        // The agent already searched Secret Service with the helper's schema.
        // Skip a second lookup in the helper, leaving profile flags untouched.
        for key in ["password", "cert-pass", "http-proxy-password"] {
            if values.contains_key(key) {
                continue;
            }

            let flag = format!("{key}-flags");
            let flags = self
                .data
                .get(&flag)
                .and_then(|value| value.parse::<u32>().ok());
            self.data.insert(
                flag,
                (flags.unwrap_or_default() | NOT_SAVED).to_string().into(),
            );
        }

        for (prefix, entries) in [("DATA", &self.data), ("SECRET", values)] {
            for (key, value) in entries {
                if key.contains(['\n', '\r', '\0']) || value.contains(['\n', '\r', '\0']) {
                    return Err(io::ErrorKind::InvalidData.into());
                }

                writeln!(input, "{prefix}_KEY={key}\n{prefix}_VAL={}\n", &**value)?;
            }
        }

        input.write_all(b"DONE\n\n")?;
        input.rewind()?;
        let (output, writer) = UnixStream::pair()?;
        output.set_nonblocking(true)?;
        let mut command = Command::new(helper()?);
        command.args(["-u", uuid, "-n", name, "-s", SERVICE, "--external-ui-mode"]);

        if flags & ALLOW_INTERACTION != 0 {
            command.arg("-i");
        }

        if flags & REQUEST_NEW != 0 {
            command.arg("-r");
        }

        for hint in hints.iter().filter_map(string) {
            command.arg(format!("--hint={hint}"));
        }

        command
            .stdin(input)
            .stdout(Stdio::from(OwnedFd::from(writer)))
            .stderr(Stdio::null());
        let child = stilra_sys::inherit::spawn_bound(command)?;

        Ok(Dialog {
            child,
            output,
            bytes: Vec::with_capacity(OUTPUT_LIMIT + 1),
        })
    }
}

impl Dialog {
    pub fn ready(&mut self, fresh: bool) -> io::Result<Option<Fields>> {
        match (&self.output)
            .take((OUTPUT_LIMIT + 1 - self.bytes.len()) as u64)
            .read_to_end(&mut self.bytes)
        {
            _ if self.bytes.len() > OUTPUT_LIMIT => Err(io::ErrorKind::InvalidData.into()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
            Ok(_) if self.child.wait()?.success() => parse(&self.bytes, fresh).map(Some),
            Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

impl AsFd for Dialog {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.output.as_fd()
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        stilra_sys::secret::erase(&mut self.bytes);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn helper() -> io::Result<std::path::PathBuf> {
    if let Some(path) = option_env!("STILRA_OPENVPN_AUTH_DIALOG") {
        let path = std::path::Path::new(path);

        if path.is_absolute() {
            return Ok(path.to_owned());
        }
    }

    [
        "/usr/libexec",
        "/usr/lib/NetworkManager",
        "/usr/libexec/NetworkManager",
    ]
    .into_iter()
    .map(|dir| std::path::Path::new(dir).join("nm-openvpn-auth-dialog"))
    .find(|path| path.is_file())
    .ok_or_else(|| io::Error::other("OpenVPN authentication dialog unavailable"))
}

fn parse(bytes: &[u8], fresh: bool) -> io::Result<Fields> {
    let text = std::str::from_utf8(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    // Borrow even ignored Value lines, including invalid or canceled replies.
    let mut sections = Vec::new();
    for line in stilra_keyfile::lines(text) {
        match line {
            Line::Group(name) => sections.push((name, std::collections::BTreeMap::new())),
            Line::Entry { key, value } => {
                if let Some((_, section)) = sections.last_mut() {
                    section.entry(key).or_insert(value);
                }
            }
        }
    }
    let (_, ui) = sections
        .iter()
        .find(|(name, _)| *name == UI)
        .ok_or(io::ErrorKind::InvalidData)?;

    if ui.get("Version").copied() != Some("2") {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let mut fields = Fields {
        required: Vec::new(),
        values: Secrets::new(),
        challenge: None,
    };

    for &(name, ref section) in sections.iter().filter(|(name, _)| *name != UI) {
        let challenge = matches!(name, HIDDEN | VISIBLE);
        let key = if challenge { RESPONSE } else { name };
        let ask = section.get("ShouldAsk").copied() == Some("true");
        let value = section.get("Value").filter(|value| !value.is_empty());

        if key == "username" {
            continue;
        }

        if let Some(value) = value.filter(|_| !challenge && (!fresh || key == "no-secret")) {
            fields
                .values
                .insert(key.to_owned(), ini::unescape(value).into());
        } else if ask {
            let mut field = Field::new(key.to_owned());

            if let Some(label) = section.get("Label").filter(|label| !label.is_empty()) {
                field.label = ini::unescape(label);
            }

            field.echo = section.get("ForceEcho").copied() == Some("true")
                || section.get("IsSecret").copied() == Some("false");
            fields.required.push(field);

            if challenge {
                fields.challenge = ui.get("Description").copied().map(ini::unescape);
            }
        }
    }

    Ok(fields)
}

#[test]
fn pending_secret_copies_from_helper() {
    let reply = b"[VPN Plugin UI]\nVersion=2\n[password]\nValue=synthetic-erasure-canary\\svalue\n";
    assert!(parse(reply, true).unwrap().values.is_empty());
    let fields = parse(reply, false).unwrap();
    assert_eq!(
        &*fields.values["password"],
        "synthetic-erasure-canary value"
    );
    assert!(parse(b"[password]\nValue=synthetic-erasure-canary", false).is_err());
}
