//! Fixed external programs, resolved at build time from the Nix store.
use std::{
    io::{self, Write},
    net::IpAddr,
    os::unix::net::UnixDatagram,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use stilra_json::{Value, parse};
use stilra_os::permissions::verified_tool;
use stilra_share_guard::check::Neighbour;
use stilra_sys_proc::process_output::run_timeout;

pub const SAMBA_CONFIG: &str = "/etc/samba/smb.conf";

pub fn command(path: Option<&str>) -> io::Result<Command> {
    let path = path.ok_or(io::ErrorKind::NotFound)?;
    let mut command = Command::new(verified_tool(Path::new(path))?);
    command
        .env_clear()
        .env("LC_ALL", "C.UTF-8")
        .current_dir("/")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

pub fn output(path: Option<&str>, args: &[&str]) -> io::Result<Vec<u8>> {
    let mut command = command(path)?;
    command.args(args);
    let (status, bytes) = run_timeout(command, Duration::from_secs(5), || false, 1 << 20)?;
    status
        .success()
        .then_some(bytes)
        .ok_or_else(|| io::ErrorKind::Other.into())
}

/// Feed a script to `nft -f -` or `ipset restore`, one transaction each.
pub fn feed(path: Option<&str>, args: &[&str], script: &str) -> io::Result<()> {
    let mut command = command(path)?;
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    let mut child = command.spawn()?;
    child
        .stdin
        .take()
        .ok_or(io::ErrorKind::BrokenPipe)?
        .write_all(script.as_bytes())?;
    child
        .wait()?
        .success()
        .then_some(())
        .ok_or_else(|| io::ErrorKind::Other.into())
}

fn mac(text: &str) -> Option<[u8; 6]> {
    stilra_samba_admin::network::parse_mac(&text.to_ascii_lowercase())
}

/// The kernel's neighbour entry for `ip`, IPv4 or IPv6.
pub fn neighbour(ip: IpAddr) -> Option<Neighbour> {
    let text = ip.to_string();
    let bytes = output(
        option_env!("STILRA_IP"),
        &["-j", "neigh", "show", "to", &text],
    )
    .ok()?;
    let Ok(Value::List(rows)) = parse(&bytes) else {
        return None;
    };
    rows.iter().find_map(|row| {
        let state = row.get("state").items();
        let usable = state.iter().any(|s| {
            matches!(
                s.as_str(),
                Some("REACHABLE" | "STALE" | "DELAY" | "PROBE" | "PERMANENT")
            )
        });
        (usable && row.get("dst").as_str()? == text).then_some(())?;
        Some(Neighbour {
            interface: row.get("dev").as_str()?.into(),
            mac: mac(row.get("lladdr").as_str()?)?,
        })
    })
}

/// One structured journal record through the native protocol. A line break
/// would start a forged field, so such a record is not sent.
pub fn journal(identifier: &str, message: &str, fields: &[(&str, &str)]) {
    if let Some(text) = record(identifier, message, fields)
        && let Ok(socket) = UnixDatagram::unbound()
    {
        let _sent = socket
            .send_to(text.as_bytes(), "/run/systemd/journal/socket")
            .is_ok();
    }
}

fn record(identifier: &str, message: &str, fields: &[(&str, &str)]) -> Option<String> {
    use std::fmt::Write as _;
    if identifier.contains('\n') || message.contains('\n') {
        return None;
    }
    let mut text = format!("SYSLOG_IDENTIFIER={identifier}\nPRIORITY=5\nMESSAGE={message}\n");
    for (key, value) in fields {
        if !value.contains('\n') {
            let _ok = writeln!(text, "{key}={value}").is_ok();
        }
    }
    Some(text)
}

/// Tell systemd the firewall sets are filled.
pub fn ready() {
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
        return;
    };
    let Ok(socket) = UnixDatagram::unbound() else {
        return;
    };

    let sent = match path.to_str().and_then(|p| p.strip_prefix('@')) {
        Some(name) => {
            use std::os::linux::net::SocketAddrExt;
            std::os::unix::net::SocketAddr::from_abstract_name(name)
                .and_then(|address| socket.send_to_addr(b"READY=1", &address))
        }
        None => socket.send_to(b"READY=1", path),
    };

    if let Err(error) = sent {
        stilra_log::warn!("daemon", error = error, "systemd READY notification failed");
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn line_breaks_never_reach_the_journal() {
        let fields = [
            ("STILRA_ACCOUNT", "anna-k7f3"),
            ("STILRA_IP", "1\nSTILRA_EVENT=x"),
        ];
        let text = record("stilra-share-check", "ok", &fields).unwrap();
        assert!(text.contains("STILRA_ACCOUNT=anna-k7f3\n"));
        assert!(!text.contains("STILRA_EVENT"));
        assert_eq!(record("id", "a\nSTILRA_EVENT=refused", &[]), None);
        assert_eq!(record("id\nX=1", "a", &[]), None);
    }
}
