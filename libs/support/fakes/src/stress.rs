//! Reuse journey peers for one cancellable dialog apiece. No desktop service addresses,
//! account secrets or authentication replies are accepted on this command line.
use std::io::{self, Result};
use stilra_dbus::{Message, Value};
#[cfg(feature = "polkit")]
use stilra_fakes::exchange::Exchange;
use stilra_fakes::{bus::Peer, netsecrets, polkit::Authority, prompter, value};

pub(super) fn run(args: &[String]) -> Result<()> {
    let runtime = std::env::var("XDG_RUNTIME_DIR").map_err(io::Error::other)?;
    if !std::path::Path::new(&runtime)
        .file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"wm-flow-"))
        || !std::path::Path::new("/etc/stilra/headless-fixtures").is_file()
    {
        return Err(io::Error::other("expected a private headless benchmark"));
    }

    let [kind] = args else {
        return Err(io::Error::other("expected a prompt kind"));
    };
    if kind == "brightness" {
        let mut peer = Peer::connect(&format!("unix:path={runtime}/system-bus"))?;
        peer.claim("org.freedesktop.login1")?;
        super::ready();
        for _ in 0..2 {
            let call = peer.call_from("SetBrightness")?;
            let [Value::String(class), Value::String(device), Value::U32(raw)] =
                call.body.as_slice()
            else {
                return Err(io::Error::other("expected backlight request"));
            };
            println!("{class} {device} {raw}");
            peer.send(call.reply(vec![]))?;
        }
        return Ok(());
    }
    let address = format!("unix:path={runtime}/session-bus");
    if kind == "polkit" {
        let mut authority = Authority::start(&address)?;
        super::ready();
        let agent = authority.serve_registration("stress")?;
        let serial = authority.begin_authentication(&agent, "cancel")?;
        authority.response(serial)?;
        return Ok(());
    }
    let mut peer = Peer::connect(&address)?;
    match kind.as_str() {
        "network" => {
            peer.claim(netsecrets::NM)?;
            super::ready();
            let agent = netsecrets::register(&mut peer)?;
            let profile = netsecrets::Profile::new("fixture").save(false);
            let serial = netsecrets::get_secrets(&mut peer, &agent, &profile, &["password"], 3)?;
            peer.reply_to(serial)?;
        }
        #[cfg(feature = "polkit")]
        "keyring" => {
            super::ready();
            prompter::wait_owned(&mut peer, prompter::NAME)?;
            prompter::begin_prompting(&mut peer, prompter::CALLBACK)?;
            let first = prompter::ready(&mut peer)?;
            let mut exchange = Exchange::new()?;
            exchange.receive(&first.exchange)?;
            prompter::perform(&mut peer, prompter::CALLBACK, false, &exchange.public())?;
            prompter::ready(&mut peer)?;
        }
        "picker" => {
            let backend = "org.freedesktop.impl.portal.desktop.wm";
            peer.claim("org.freedesktop.portal.Desktop")?;
            super::ready();
            prompter::wait_owned(&mut peer, backend)?;
            let access = peer.send(Message::call(
                backend,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.impl.portal.Access",
                "AccessDialog",
                vec![
                    value::path("/org/freedesktop/portal/desktop/request/1_1/access"),
                    value::string("org.stilra.Stress"),
                    value::string(""),
                    value::string("Allow the test application to take screenshots?"),
                    value::string(""),
                    value::string(""),
                    value::properties([]),
                ],
            ))?;
            peer.reply_to(access)?;
            let serial = peer.send(Message::call(
                backend,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.impl.portal.Screenshot",
                "PickColor",
                vec![
                    value::path("/org/freedesktop/portal/desktop/request/1_1/stress"),
                    value::string("org.stilra.Stress"),
                    value::string(""),
                    value::properties([]),
                ],
            ))?;
            peer.reply_to(serial)?;
        }
        _ => return Err(io::Error::other("unknown stress prompt")),
    }
    Ok(())
}
