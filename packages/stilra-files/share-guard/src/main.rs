//! `run BACKEND`: the root service. `close BACKEND`: empty every set.
//! `check USER IP SHARE`: Samba's connection check. `notify`: the owner's
//! session shows notices and offers Allow and Block. `dial HOST PORT IF`:
//! ssh's proxy command, connecting through one interface.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(test, allow(clippy::unwrap_used, reason = "tests assert via unwrap"))]

mod attempts;
mod check_notice;
mod connection;
mod daemon;
mod dial;
mod notify;
mod sighting;
mod tools;

use std::process::ExitCode;
use stilra_share_guard::firewall::Backend;

fn backend(name: Option<&str>) -> Option<Backend> {
    match name? {
        "nftables" => Some(Backend::Nftables),
        "iptables" => Some(Backend::Iptables),
        _ => None,
    }
}

fn main() -> ExitCode {
    let _logs = stilra_log::init_stderr("share-guard");
    let args: Vec<String> = std::env::args().skip(1).take(5).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let ok = match words.as_slice() {
        ["run", name] => match backend(Some(name)) {
            Some(b) => match daemon::run(b) {
                Ok(()) => true,
                Err(error) => {
                    stilra_log::error!("daemon", error = error, "share-guard exited with error");
                    false
                }
            },
            None => false,
        },
        ["close", name] => match backend(Some(name)) {
            Some(b) => match daemon::close(b) {
                Ok(()) => true,
                Err(error) => {
                    stilra_log::error!("daemon", error = error, "share-guard close failed");
                    false
                }
            },
            None => false,
        },
        ["check", user, ip, share] => connection::check(user, ip, share),
        ["dial", host, port, interface] => dial::run(host, port, interface),
        ["notify"] => match notify::run() {
            Ok(()) => true,
            Err(error) => {
                stilra_log::error!("notify", error = error, "share-guard notify failed");
                false
            }
        },
        _ => false,
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
