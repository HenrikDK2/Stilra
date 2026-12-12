//! Exercise the real network agent and a separate Secret Service peer on
//! private buses. No prompt, system profile or installed keyring is involved.
use std::io::Result;
use std::process::{Command, Stdio};
use stilra_dbus::{Kind, Value, testing::TestBus};
use stilra_fakes::{
    bus::Peer,
    keyring,
    netsecrets::{self as nm, Profile},
    value::{bytes, path, string, string_map, variant},
};

#[test]
fn encrypted_transfer_and_current_use_without_protected_storage() -> Result<()> {
    let bus = TestBus::start().expect("private dbus-daemon");
    let mut peer = Peer::connect(bus.address())?;
    peer.claim(nm::NM)?;
    peer.claim(keyring::NAME)?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_stilra-polkit"))
        .args(["--watch-parent", "--network"])
        .env("DBUS_SESSION_BUS_ADDRESS", bus.address())
        .env("DBUS_SYSTEM_BUS_ADDRESS", bus.address())
        .stdin(Stdio::piped())
        .spawn()?;
    let agent = nm::register(&mut peer)?;
    let profile = Profile::new("stored");
    let read = nm::get_secrets(&mut peer, &agent, &profile, &["password"], 0)?;
    keyring::stored_password(&mut peer, read)?;
    nm::expect_secret(&mut peer, read, "stored-secret")?;

    let supplied = profile.clone().password("current-use");
    let save = nm::save_secrets(&mut peer, &agent, &supplied)?;
    keyring::store(&mut peer, "stored", "current-use", None)?;
    assert_eq!(peer.reply_to(save)?.kind, Kind::Return);

    for key in [string(""), bytes(&[1]), bytes(&[2; 129])] {
        let save = nm::save_secrets(&mut peer, &agent, &supplied)?;
        let open = peer.call_from("OpenSession")?;
        assert_eq!(open.body[0], string(keyring::ALGORITHM));
        peer.send(open.reply(vec![variant(key), path(keyring::SESSION)]))?;
        assert!(nm::expect_error(&mut peer, save)?.ends_with(".Failed"));
    }

    let read = nm::get_secrets(&mut peer, &agent, &supplied, &["password"], 0)?;
    let open = peer.call_from("OpenSession")?;
    assert_eq!(open.body[0], string(keyring::ALGORITHM));
    peer.send(open.error("org.freedesktop.DBus.Error.NotSupported", "unsupported"))?;
    nm::expect_secret(&mut peer, read, "current-use")?;

    for malformed in 0..3 {
        let read = nm::get_secrets(&mut peer, &agent, &profile, &["password"], 0)?;
        let exchange = keyring::search(&mut peer, "stored", &[keyring::ITEM], Some(read), &[])?;
        let attrs = peer.call_from("Get")?;
        peer.send(attrs.reply(vec![variant(string_map([("setting-key", "password")]))]))?;
        let get = peer.call_from("GetSecret")?;
        let mut secret = keyring::secret_value(&exchange, "stored-secret")?;
        let Value::Struct(fields) = &mut secret else {
            unreachable!()
        };
        match malformed {
            0 => fields[0] = path("/another/session"),
            1 => fields[1] = bytes(&[]),
            // Flip the final padding byte from 3 to 0 via the IV.
            _ => {
                let mut iv = keyring::octets(&fields[1]);
                iv[15] ^= 3;
                fields[1] = bytes(&iv);
            }
        }
        peer.send(get.reply(vec![secret]))?;
        assert!(nm::expect_error(&mut peer, read)?.ends_with(".NoSecrets"));
    }
    while let Some(message) = peer.take_pending() {
        assert_ne!(
            message.kind,
            Kind::Call,
            "unexpected call {:?}",
            message.member
        );
    }
    drop(child.stdin.take());
    assert!(child.wait()?.success());
    Ok(())
}
