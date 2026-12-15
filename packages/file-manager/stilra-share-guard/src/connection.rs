//! Samba's `root preexec` for every share connection. Any error refuses.
use std::{fs::OpenOptions, net::IpAddr, os::unix::fs::OpenOptionsExt, path::Path};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    devices::{self, Bans},
    known,
};
use stilra_share_guard::{
    audit::{CHECK_IDENTIFIER, CheckKind},
    check::{self, Request, State},
    runtime::{ALLOWED, Allowed},
};

use super::tools;

fn read(path: &str) -> Option<Vec<u8>> {
    match stilra_sys::fs::read_regular_limited(Path::new(path), 1 << 20) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
        Err(_) => None,
    }
}

fn client(text: &str) -> Option<IpAddr> {
    let ip: IpAddr = text.parse().ok()?;
    Some(match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    })
}

/// The folder as it is now: still its owner's, reached without links, not
/// the home folder, hidden or holding keys.
fn folder_safe(export: &stilra_samba_admin::Export) -> bool {
    let Some(uid) = stilra_samba_admin::uid_of(&export.owner) else {
        return false;
    };
    let Ok((_, home)) = stilra_samba_admin::account(uid) else {
        return false;
    };
    stilra_samba_admin::target(uid, &export.path).is_ok()
        && stilra_samba_admin::safety::check(&export.path, &home).is_ok()
}

fn decide(user: &str, ip: IpAddr, share: &str) -> Option<check::Decision> {
    let exports = stilra_samba_admin::exports().ok()?;
    let export = exports
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(share))?;
    let people = stilra_samba_admin::people().ok()?;
    let bans = Bans::decode(&read(devices::BANS)?)?;
    let allowed = std::fs::read(ALLOWED)
        .ok()
        .and_then(|bytes| Allowed::decode(&bytes));
    let members = export.people();
    let state = State {
        folder_safe: folder_safe(export),
        people: &people,
        members: &members,
        allowed: allowed.as_ref(),
        bans: &bans,
    };
    let request = Request {
        account: user,
        ip,
        share,
    };
    let neighbour = tools::neighbour(ip);
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(devices::PINS).with_file_name("lock"))
        .ok()?;
    lock.lock().ok()?;
    let mut pins = devices::decode_pins(&read(devices::PINS)?)?;
    let decision = check::decide(&request, &state, neighbour.as_ref(), &mut pins);
    let mut changed = decision.kind == CheckKind::Pinned;
    if changed {
        save(devices::PINS, &pins)?;
    }
    if let (CheckKind::NewDevice, Some(device)) = (decision.kind, decision.device) {
        let mut waiting = devices::decode_pins(&read(devices::WAITING)?).unwrap_or_default();
        let list = waiting.entry(user.to_owned()).or_default();
        if !list.contains(&device) {
            list.push(device);
            // The newest few per person; older attempts drop off.
            if list.len() > 8 {
                list.remove(0);
            }
            save(devices::WAITING, &waiting)?;
            changed = true;
        }
    }
    if let Some(device) = decision.device.filter(|d| d.pinnable()) {
        changed |= saw(device).is_some();
    }
    // The owner's view is a convenience; the decision stands either way.
    if changed {
        let _ = stilra_samba_admin::view::publish();
    }
    Some(decision)
}

/// Record when a device last tried; `None` when nothing changed or the
/// record could not be kept, which never affects the decision.
fn saw(device: devices::Device) -> Option<()> {
    let mut seen = known::decode(&read(known::KNOWN)?).unwrap_or_default();
    known::saw(&mut seen, device, devices::now()).then_some(())?;
    let text = known::encode(&seen)?;
    AtomicWrite::private(known::KNOWN)
        .write(text.as_bytes())
        .ok()
}

fn save(path: &str, pins: &devices::Pins) -> Option<()> {
    let text = devices::encode_pins(pins)?;
    AtomicWrite::private(path).write(text.as_bytes()).ok()
}

pub fn check(user: &str, ip: &str, share: &str) -> bool {
    let Some(address) = client(ip) else {
        return false;
    };
    let user = user.to_ascii_lowercase();
    let decision = decide(&user, address, share);
    let kind = decision.as_ref().map_or(CheckKind::Refused, |d| d.kind);
    let device = decision
        .as_ref()
        .and_then(|d| d.device)
        .map(|d| d.to_string())
        .unwrap_or_default();
    let address = address.to_string();
    let message = match kind {
        CheckKind::Opened => format!("{user} opened {share} from {device} ({address})"),
        CheckKind::Pinned => {
            format!("{user} opened {share} from new pinned device {device} ({address})")
        }
        CheckKind::NewDevice => {
            format!("{user} refused on {share}: new device {device} ({address})")
        }
        CheckKind::Refused => format!("{user} refused on {share} from {address}"),
    };
    tools::journal(
        CHECK_IDENTIFIER,
        &message,
        &[
            ("STILRA_EVENT", kind.text()),
            ("STILRA_ACCOUNT", &user),
            ("STILRA_IP", &address),
            ("STILRA_SHARE", &share.to_lowercase()),
            ("STILRA_DEVICE", &device),
        ],
    );
    decision.is_some_and(|d| d.admitted())
}
