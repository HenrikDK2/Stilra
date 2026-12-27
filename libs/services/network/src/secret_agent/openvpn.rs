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
    process::{Child, Command, ExitStatus, Stdio},
};

use stilra_dbus::Value;
use stilra_desktop_api::ini;
use stilra_desktop_api::keyfile::Line;
use stilra_sys::{event::Poll, peercred::PeerProcess};

pub(super) const SERVICE: &str = "org.freedesktop.NetworkManager.openvpn";
pub(super) const RESPONSE: &str = "challenge-response";
const HIDDEN: &str = "x-dynamic-challenge:challenge-response";
const VISIBLE: &str = "x-dynamic-challenge-echo:challenge-response";
const OUTPUT_LIMIT: usize = 64 * 1024;
const UI: &str = "VPN Plugin UI";
const OUTPUT: u64 = 1;
const EXIT: u64 = 2;

pub(super) struct OpenVpn {
    pub data: Secrets,
}

pub(super) struct Dialog {
    child: ChildGuard,
    process: PeerProcess,
    poll: Poll,
    output: UnixStream,
    bytes: Vec<u8>,
    output_done: bool,
    status: Option<ExitStatus>,
}

struct ChildGuard(Child);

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
        Dialog::new(stilra_sys::inherit::spawn_bound(command)?, output)
    }
}

impl Dialog {
    fn new(child: Child, output: UnixStream) -> io::Result<Self> {
        let child = ChildGuard(child);
        let process = PeerProcess::from_pid(child.0.id())?;
        let poll = Poll::new()?;
        output.set_nonblocking(true)?;
        poll.watch(output.as_fd(), OUTPUT)?;
        poll.watch(process.as_fd(), EXIT)?;

        Ok(Self {
            child,
            process,
            poll,
            output,
            bytes: Vec::with_capacity(OUTPUT_LIMIT + 1),
            output_done: false,
            status: None,
        })
    }

    pub fn ready(&mut self, fresh: bool) -> io::Result<Option<Fields>> {
        while let Some(token) = self.poll.try_wait()? {
            match token {
                OUTPUT => self.read_output()?,
                EXIT => {
                    let Some(status) = self.child.0.try_wait()? else {
                        return Ok(None);
                    };
                    self.poll.unwatch(self.process.as_fd())?;
                    self.status = Some(status);
                }
                _ => {}
            }
        }

        match self.status {
            Some(status) if !status.success() => Err(io::ErrorKind::InvalidData.into()),
            Some(_) if self.output_done => parse(&self.bytes, fresh).map(Some),
            _ => Ok(None),
        }
    }

    fn read_output(&mut self) -> io::Result<()> {
        match (&self.output)
            .take((OUTPUT_LIMIT + 1 - self.bytes.len()) as u64)
            .read_to_end(&mut self.bytes)
        {
            _ if self.bytes.len() > OUTPUT_LIMIT => Err(io::ErrorKind::InvalidData.into()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(error),
            Ok(_) => {
                self.output_done = true;
                self.poll.unwatch(self.output.as_fd())
            }
        }
    }
}

impl AsFd for Dialog {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.poll.as_fd()
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        stilra_sys::secret::erase(&mut self.bytes);
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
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
    for line in stilra_desktop_api::keyfile::lines(text) {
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

#[cfg(test)]
mod tests;
