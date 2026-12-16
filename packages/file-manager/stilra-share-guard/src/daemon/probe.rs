//! Ask a router on one interface to prove its key with curl (HTTPS, 443) or
//! ssh (22). Both run without a shell, configuration files, credentials or
//! proxies, bound to the interface and limited by [`PROBE_SECS`]. Only the
//! finished handshake matters: the certificate's CA, names and dates do not.
use std::{net::IpAddr, time::Duration};
use stilra_samba_admin::fingerprint::Anchor;
use stilra_share_guard::anchor::{self, Method, PROBE_OUTPUT, PROBE_SECS};
use stilra_sys::process_output::run_timeout;

use crate::tools;

/// Interface names reach the tools as arguments: letters, digits, `-_.`.
fn safe(interface: &str) -> bool {
    (1..16).contains(&interface.len())
        && interface
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The router as a host name: link-local IPv6 needs the interface as scope.
fn host(router: IpAddr, interface: &str, separator: &str) -> String {
    match router {
        IpAddr::V6(v6) if v6.is_unicast_link_local() => format!("{v6}{separator}{interface}"),
        other => other.to_string(),
    }
}

fn run(path: Option<&str>, args: &[String]) -> Option<Vec<u8>> {
    let mut command = tools::command(path).ok()?;
    command.args(args);
    let limit = Duration::from_secs(PROBE_SECS + 2);
    // Exit codes say nothing here: curl may time out after the handshake.
    run_timeout(command, limit, || false, PROBE_OUTPUT)
        .ok()
        .map(|(_, out)| out)
}

fn tls(router: IpAddr, interface: &str) -> Option<Anchor> {
    let url = match router {
        IpAddr::V6(_) => format!("https://[{}]/", host(router, interface, "%25")),
        IpAddr::V4(_) => format!("https://{router}/"),
    };
    let secs = PROBE_SECS.to_string();
    let args = [
        "-q",
        "--silent",
        "--head",
        "--insecure",
        "--proto",
        "=https",
        "--noproxy",
        "*",
        "--connect-timeout",
        "2",
        "--max-time",
        &secs,
        "--interface",
        &format!("if!{interface}"),
        "--output",
        "/dev/null",
        "--write-out",
        "%{certs}",
        &url,
    ];
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let out = run(option_env!("STILRA_CURL"), &args)?;
    anchor::tls_key(&out).map(Anchor::Tls)
}

fn ssh(router: IpAddr, interface: &str, kind: Option<&str>) -> Option<Anchor> {
    let mut options = vec![
        "BatchMode=yes".to_string(),
        "ConnectTimeout=2".into(),
        "ConnectionAttempts=1".into(),
        format!("BindInterface={interface}"),
        "StrictHostKeyChecking=no".into(),
        "UserKnownHostsFile=/dev/null".into(),
        "GlobalKnownHostsFile=/dev/null".into(),
        "CheckHostIP=no".into(),
        "UpdateHostKeys=no".into(),
        "PubkeyAuthentication=no".into(),
        "PasswordAuthentication=no".into(),
        "KbdInteractiveAuthentication=no".into(),
        "GSSAPIAuthentication=no".into(),
        "HostbasedAuthentication=no".into(),
        "IdentitiesOnly=yes".into(),
        "IdentityFile=none".into(),
        "IdentityAgent=none".into(),
        "ProxyCommand=none".into(),
        "ControlPath=none".into(),
        "PermitLocalCommand=no".into(),
    ];
    if let Some(kind) = kind {
        options.push(format!(
            "HostKeyAlgorithms={}",
            anchor::ssh_algorithms(kind)
        ));
    }
    let mut args: Vec<String> = ["-F", "none", "-v", "-T", "-n", "-E", "/proc/self/fd/1"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    for option in options {
        args.extend(["-o".into(), option]);
    }
    args.extend(["-p", "22", "-l", "stilra-check", "--"].map(String::from));
    args.push(host(router, interface, "%"));
    let out = run(option_env!("STILRA_SSH"), &args)?;
    anchor::ssh_key(&out)
}

/// The key the router proved on `interface`. `Some(Anchor::None)` when, at
/// trust time, it offered none; `None` when a pinned method proved nothing.
pub fn prove(router: IpAddr, interface: &str, method: &Method) -> Option<Anchor> {
    if !safe(interface) {
        return None;
    }
    match method {
        Method::Any => Some(
            tls(router, interface)
                .or_else(|| ssh(router, interface, None))
                .unwrap_or(Anchor::None),
        ),
        Method::Tls => tls(router, interface),
        Method::Ssh(kind) => ssh(router, interface, Some(kind)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_local_routers_carry_their_interface_and_odd_names_never_run() {
        let v6: IpAddr = "fe80::1".parse().unwrap();
        assert_eq!(host(v6, "eth0", "%25"), "fe80::1%25eth0");
        let global: IpAddr = "fd00::1".parse().unwrap();
        assert_eq!(host(global, "eth0", "%"), "fd00::1");
        assert_eq!(host("10.0.0.1".parse().unwrap(), "eth0", "%"), "10.0.0.1");
        assert!(safe("enp4s0") && safe("wlp2s0.1"));
        for bad in ["", "a b", "eth0;x", "0123456789abcdef"] {
            assert!(!safe(bad), "{bad}");
        }
        assert_eq!(prove(v6, "a b", &Method::Any), None);
    }
}
