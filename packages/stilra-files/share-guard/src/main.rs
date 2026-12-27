//! `run BACKEND`: the root service. `close BACKEND`: empty every set.
//! `check USER IP SHARE`: Samba's connection check. `notify`: the owner's
//! session shows notices and offers Allow and Block. `dial HOST PORT IF`:
//! ssh's proxy command, connecting through one interface.
#![forbid(unsafe_code)]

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
    let args: Vec<String> = std::env::args().skip(1).take(5).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let ok = match words.as_slice() {
        ["run", name] => backend(Some(name)).is_some_and(|b| daemon::run(b).is_ok()),
        ["close", name] => backend(Some(name)).is_some_and(|b| daemon::close(b).is_ok()),
        ["check", user, ip, share] => connection::check(user, ip, share),
        ["dial", host, port, interface] => dial::run(host, port, interface),
        ["notify"] => notify::run().is_ok(),
        _ => false,
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
