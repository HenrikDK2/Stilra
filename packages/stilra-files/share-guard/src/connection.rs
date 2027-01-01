//! Samba's `root preexec` for every share connection. Any error refuses.
use std::{net::IpAddr, path::Path};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    attempt::Reason,
    devices::{self, Bans},
    folder::{Place, Record},
};
use stilra_share_guard::{
    audit::{CHECK_IDENTIFIER, CheckKind},
    check::{self, Request, State},
    defense::Source,
    runtime::{ALLOWED, Allowed},
};

use super::{attempts, check_notice, tools};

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

/// The folder as it is now: the one that was shared, still its owner's,
/// reached without links, not the home folder, hidden or holding keys. Files
/// has the helper record the folder of an older share.
fn folder_safe(record: &Record) -> bool {
    let export = &record.export;
    let Some(uid) = stilra_samba_admin::uid_of(&export.owner) else {
        return false;
    };
    let Ok((_, home)) = stilra_samba_admin::account(uid) else {
        return false;
    };
    Place::read(uid, &export.path, &home)
        .is_ok_and(|now| record.place.is_none_or(|p| p.folder.same(now.folder)))
        && stilra_samba_admin::safety::check(&export.path, &home).is_ok()
}

fn decide(user: &str, ip: IpAddr, share: &str) -> Result<check::Decision, Reason> {
    let neighbour = tools::neighbour(ip);
    // Read under the lock: whoever takes a person's devices away does it
    // after their access ended, so a late connection can't pin one again.
    let _lock = devices::lock().map_err(|_| Reason::State)?;
    let records = stilra_samba_admin::records().map_err(|_| Reason::State)?;
    let record = records
        .iter()
        .find(|r| r.export.name.eq_ignore_ascii_case(share))
        .ok_or(Reason::Share)?;
    let export = &record.export;
    let owner = stilra_samba_admin::uid_of(&export.owner);
    let state = || -> Option<_> {
        let people = stilra_samba_admin::people().ok()?;
        let bans = Bans::decode(&read(devices::BANS)?)?;
        Some((people, bans))
    };
    let (people, bans) = state().ok_or(Reason::State)?;
    let allowed = std::fs::read(ALLOWED)
        .ok()
        .and_then(|bytes| Allowed::decode(&bytes));
    let members = export.people();
    let state = State {
        folder_safe: folder_safe(record),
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
    let mut pins =
        devices::decode_pins(&read(devices::PINS).ok_or(Reason::State)?).ok_or(Reason::State)?;
    let decision = check::decide(&request, &state, neighbour.as_ref(), &mut pins);
    let mut changed = decision.kind == CheckKind::Pinned;
    if changed {
        save(devices::PINS, &pins).ok_or(Reason::State)?;
    }
    if let (CheckKind::NewDevice, Some(device)) = (decision.kind, decision.device) {
        let waiting = read(devices::WAITING).ok_or(Reason::State)?;
        let mut waiting = waiting_devices(&waiting)?;
        let list = waiting.entry(user.to_owned()).or_default();
        if !list.contains(&device) {
            list.push(device);
            // The newest few per person; older attempts drop off.
            if list.len() > 8 {
                list.remove(0);
            }
            save(devices::WAITING, &waiting).ok_or(Reason::State)?;
            changed = true;
        }
    }
    let device = decision.device.unwrap_or(devices::Device::Ip(ip));
    changed |= super::sighting::record(device, ip) == Some(true);
    changed |= owner.is_some_and(|owner| attempts::note(owner, share, ip, decision.reason));
    // A waiting device must reach the owner's view; the decision stands either way.
    if changed {
        publish_with_backoff(stilra_samba_admin::view::publish);
    }
    Ok(decision)
}

/// Publish until it works: four tries (no sleeping: real time is off limits here).
fn waiting_devices(bytes: &[u8]) -> Result<devices::Pins, Reason> {
    devices::decode_pins(bytes).ok_or(Reason::State)
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn waiting_devices_distinguish_absent_and_corrupt_state() {
    assert!(waiting_devices(b"").unwrap().is_empty());
    assert!(matches!(waiting_devices(b"damaged"), Err(Reason::State)));
}

fn publish_with_backoff<E>(mut publish: impl FnMut() -> Result<(), E>) -> bool {
    if (0..4).any(|_| publish().is_ok()) {
        return true;
    }

    stilra_log::warn!("connection", "the owner view could not be published");
    false
}

fn save(path: &str, pins: &devices::Pins) -> Option<()> {
    let text = devices::encode_pins(pins)?;
    AtomicWrite::private(path).write(text.as_bytes()).ok()
}

/// A share name for the journal: printable, one line.
fn clean(share: &str) -> String {
    share.chars().filter(|c| !c.is_control()).take(80).collect()
}

pub fn check(user: &str, ip: &str, share: &str) -> bool {
    let user = user.to_ascii_lowercase();
    let Some(address) = client(ip) else {
        log(
            CheckKind::Refused,
            &user,
            ip,
            share,
            "",
            Some(Reason::Address),
        );
        return false;
    };

    let decision = decide(&user, address, share).unwrap_or_else(|reason| check::Decision {
        kind: CheckKind::Refused,
        device: None,
        reason: Some(reason),
    });
    if matches!(decision.kind, CheckKind::Pinned | CheckKind::NewDevice)
        && let Some(device) = decision.device
        && check_notice::send(
            &user,
            Source {
                device,
                ip: address,
            },
            decision.kind == CheckKind::NewDevice,
        )
        .is_err()
    {
        tools::journal(CHECK_IDENTIFIER, "couldn't queue a device notice", &[]);
    }

    let device_text = decision
        .device
        .map(|device| device.to_string())
        .unwrap_or_default();
    log(
        decision.kind,
        &user,
        &address.to_string(),
        share,
        &device_text,
        decision.reason,
    );
    decision.admitted()
}

/// The message names the share and the reason. The fields retain the
/// structured connection audit.
fn log(kind: CheckKind, user: &str, address: &str, share: &str, device: &str, why: Option<Reason>) {
    let name = clean(share);
    let reason = why.map_or("", |r| r.code());
    let message = match kind {
        CheckKind::Opened => format!("opened {name}"),
        CheckKind::Pinned => format!("opened {name} from a new pinned device"),
        CheckKind::NewDevice => format!("refused on {name}: {reason}"),
        CheckKind::Refused => format!("refused on {name}: {reason}"),
    };
    tools::journal(
        CHECK_IDENTIFIER,
        &message,
        &[
            ("STILRA_EVENT", kind.text()),
            ("STILRA_ACCOUNT", user),
            ("STILRA_IP", address),
            ("STILRA_SHARE", &clean(&share.to_lowercase())),
            ("STILRA_DEVICE", device),
            ("STILRA_REASON", reason),
        ],
    );
}

#[cfg(test)]
mod backoff_tests {
    use super::publish_with_backoff;

    #[test]
    fn a_failing_publish_is_retried_until_it_works() {
        let mut calls = 0;
        let ok = publish_with_backoff(|| {
            calls += 1;
            if calls < 3 { Err(()) } else { Ok(()) }
        });
        assert!(ok && calls == 3);
        let mut calls = 0;
        assert!(!publish_with_backoff(|| {
            calls += 1;
            Err::<(), ()>(())
        }));
        assert_eq!(calls, 4);
    }
}
