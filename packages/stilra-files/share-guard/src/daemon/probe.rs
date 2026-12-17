//! Ask a router on one interface to prove its key with curl (HTTPS, 443) or
//! ssh (22). Both run without a shell, configuration files, credentials or
//! proxies, bound to the interface and limited by [`PROBE_SECS`]. Only the
//! finished handshake matters: the certificate's CA, names and dates do not.
use std::{net::IpAddr, time::Duration};
use stilra_samba_admin::fingerprint::Anchor;
use stilra_share_guard::anchor::{self, Method, PROBE_OUTPUT, PROBE_SECS};
use stilra_sys_proc::process_output::run_timeout;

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

/// curl's exit status for a pinned key that did not match.
const PINNED_MISMATCH: i32 = 90;

fn run(path: Option<&str>, args: &[String]) -> Option<(Option<i32>, Vec<u8>)> {
    let mut command = tools::command(path).ok()?;
    command.args(args);
    let limit = Duration::from_secs(PROBE_SECS + 2);
    run_timeout(command, limit, || false, PROBE_OUTPUT)
        .ok()
        .map(|(status, out)| (status.code(), out))
}

/// curl's arguments for one probe. `pinned`: the key the router must hold,
/// checked by curl itself; without it, curl prints the key it saw.
fn curl_args(url: &str, interface: &str, pinned: Option<&[u8]>) -> Vec<String> {
    let secs = PROBE_SECS.to_string();
    let mut args: Vec<String> = [
        "-q",
        "--silent",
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
    ]
    .map(String::from)
    .into();
    match pinned {
        Some(key) => args.extend(["--pinnedpubkey".into(), anchor::tls_pin(key)]),
        None => args.extend(["--head", "--write-out", "%{certs}"].map(String::from)),
    }
    args.push(url.into());
    args
}

/// A key that was proven, not the stand-in for "another key".
fn real(anchor: &Anchor) -> bool {
    !matches!(anchor, Anchor::Tls(key) if key.is_empty())
}

/// A pinned probe proves the key only when curl exits cleanly. Only curl's
/// own pin mismatch counts as another key (an empty one); any other failure
/// proves nothing.
fn tls(router: IpAddr, interface: &str, pinned: Option<&[u8]>) -> Option<Anchor> {
    let url = match router {
        IpAddr::V6(_) => format!("https://[{}]/", host(router, interface, "%25")),
        IpAddr::V4(_) => format!("https://{router}/"),
    };
    let args = curl_args(&url, interface, pinned);
    let (code, out) = run(option_env!("STILRA_CURL"), &args)?;
    match pinned {
        Some(key) => match code {
            Some(0) => Some(Anchor::Tls(key.to_vec())),
            Some(PINNED_MISMATCH) => Some(Anchor::Tls(Vec::new())),
            _ => None,
        },
        // Text the server chose proves nothing: each key it shows must also
        // pass curl's pin, which only the holder of that key can.
        // A candidate the server does not hold (a pin mismatch, an empty
        // key) is skipped, never recorded.
        None => anchor::tls_candidates(&out)
            .into_iter()
            .find_map(|key| tls(router, interface, Some(&key)).filter(real)),
    }
}

/// ssh's arguments. Its socket comes from `exe dial`, bound to the interface:
/// ssh never opens one itself, so no route through another interface can
/// carry the handshake.
fn ssh_args(exe: &str, router: IpAddr, interface: &str, kind: Option<&str>) -> Option<Vec<String>> {
    let mut options = vec![
        "BatchMode=yes".to_string(),
        "ConnectTimeout=2".into(),
        "ConnectionAttempts=1".into(),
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
        "ControlPath=none".into(),
        "PermitLocalCommand=no".into(),
    ];
    if let Some(kind) = kind {
        options.push(format!(
            "HostKeyAlgorithms={}",
            anchor::ssh_algorithms(kind)
        ));
    }
    if exe
        .chars()
        .any(|c| c.is_whitespace() || "'\"\\$`;&|<>()*?[]{}!#~".contains(c))
    {
        return None;
    }
    options.push(format!("ProxyCommand={exe} dial %h %p {interface}"));
    options.push("ProxyUseFdpass=yes".into());
    let mut args: Vec<String> = ["-F", "none", "-v", "-T", "-n", "-E", "/proc/self/fd/1"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    for option in options {
        args.extend(["-o".into(), option]);
    }
    args.extend(["-p", "22", "-l", "stilra-check", "--"].map(String::from));
    args.push(host(router, interface, "%"));
    Some(args)
}

fn ssh(router: IpAddr, interface: &str, kind: Option<&str>) -> Option<Anchor> {
    let exe = std::env::current_exe().ok()?;
    let args = ssh_args(exe.to_str()?, router, interface, kind)?;
    let (_, out) = run(option_env!("STILRA_SSH"), &args)?;
    anchor::ssh_key(&out)
}

/// Whether the router resets connections to both 443 and 22 (TCP RST).
fn refused(router: IpAddr, interface: &str) -> bool {
    let wait = Duration::from_secs(PROBE_SECS);
    [443, 22].into_iter().all(|port| {
        stilra_sys_net::dial::connect_on(router, port, interface, wait)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused)
    })
}

/// The key the router proved on `interface`. `Some(Anchor::None)` when, at
/// trust time, it offered none; `None` when a pinned method failed to run
/// to an answer (not a mismatch).
pub fn prove(router: IpAddr, interface: &str, method: &Method) -> Option<Anchor> {
    if !safe(interface) {
        return None;
    }
    match method {
        // "No key" is the answer only when both ports actively refuse; a
        // timeout or an odd reply is a failed attempt, tried again later.
        Method::Any => tls(router, interface, None)
            .or_else(|| ssh(router, interface, None))
            .or_else(|| refused(router, interface).then_some(Anchor::None)),
        Method::Tls(key) => tls(router, interface, Some(key)),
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

    #[test]
    fn a_mismatch_is_never_a_recordable_key() {
        assert!(!real(&Anchor::Tls(Vec::new())));
        assert!(real(&Anchor::Tls(vec![1])) && real(&Anchor::None));
    }

    #[test]
    fn ssh_connects_only_through_the_guards_bound_socket() {
        let router: IpAddr = "fe80::1".parse().unwrap();
        let args = ssh_args("/guard", router, "eth0", None).unwrap();
        let text = args.join(" ");
        assert!(text.contains("ProxyCommand=/guard dial %h %p eth0"));
        assert!(text.contains("ProxyUseFdpass=yes"));
        assert!(!text.contains("BindInterface") && !text.contains("ProxyCommand=none"));
        assert_eq!(args.last().unwrap(), "fe80::1%eth0");
        assert_eq!(ssh_args("/a b/guard", router, "eth0", None), None);
    }

    /// Serve HTTPS on loopback with `cert`/`key` and run the pinned probe's
    /// curl arguments against it; the exit status is the proof.
    fn pinned_exit(cert: &str, key: &str, port: u16, pinned: &[u8]) -> Option<i32> {
        use std::process::{Command, Stdio};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/anchor");
        let mut server = Command::new("openssl")
            .args(["s_server", "-accept", &port.to_string(), "-www", "-cert"])
            .arg(dir.join(cert))
            .arg("-key")
            .arg(dir.join(key))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        // s_server prints ACCEPT once it listens.
        let out = server.stdout.take()?;
        let mut lines = std::io::BufRead::lines(std::io::BufReader::new(out));
        let _ready = lines.find(|line| line.as_ref().is_ok_and(|text| text == "ACCEPT"))?;
        let args = curl_args(&format!("https://127.0.0.1:{port}/"), "lo", Some(pinned));
        let status = Command::new("curl").args(&args).status();
        let _ = server.kill();
        let _ = server.wait();
        status.ok()?.code()
    }

    #[test]
    fn a_pinned_probe_succeeds_only_against_the_pinned_key() {
        let router = stilra_os::base64::decode(include_str!("../anchor/router.spki")).unwrap();
        let args = curl_args("https://192.168.1.1/", "eth0", Some(&router));
        assert!(args.iter().any(|a| a == "--pinnedpubkey"));
        assert!(!args.iter().any(|a| a == "--write-out"));
        // Needs curl and openssl on PATH; the Nix build has neither here.
        let Some(good) = pinned_exit("router.pem", "router.key", 18443, &router) else {
            return;
        };
        assert_eq!(good, 0);
        assert_eq!(
            pinned_exit("evil.pem", "evil.key", 18444, &router),
            Some(PINNED_MISMATCH)
        );
    }
}
