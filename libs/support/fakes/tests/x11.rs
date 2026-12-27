//! The raw X11 clients against a scripted X server that records every request, so a client
//! that sends a wrong atom, glyph, mask or message fails here and not in a journey.

use stilra_fakes::x11_clients as clients;
use support::*;

mod support;

#[test]
fn activate_asks_the_root_to_activate_its_mapped_window() {
    let server = serve(&[], vec![]);
    let queue = fifo();
    let path = queue.clone();
    let requests = run(server, &queue, 2, move |x| {
        clients::activate(x, "journey-x11", &path).expect("activate");
    });

    let create = requests.iter().find(|r| r.0 == 1).expect("CreateWindow");
    let window = word(&create.2, 0);
    let class = requests
        .iter()
        .find(|r| r.0 == 18 && word(&r.2, 4) == 67)
        .expect("WM_CLASS");
    assert_eq!(&class.2[20..20 + 24], b"journey-x11\0journey-x11\0");
    assert!(
        requests.iter().any(|r| r.0 == 8 && word(&r.2, 0) == window),
        "mapped"
    );

    // Atoms are handed out in request order from 100: _NET_WM_PID, then _NET_ACTIVE_WINDOW.
    let send = requests.iter().find(|r| r.0 == 25).expect("SendEvent");
    assert_eq!(word(&send.2, 0), ROOT, "sent to the root");
    assert_eq!(word(&send.2, 4), 0x180000, "substructure mask");
    assert_eq!(&send.2[8..10], &[33, 32], "ClientMessage, format 32");
    assert_eq!(word(&send.2, 12), window, "window");
    assert_eq!(word(&send.2, 16), 101, "_NET_ACTIVE_WINDOW");
    assert_eq!(word(&send.2, 20), 1, "source: application");
}

#[test]
fn buttons_log_core_and_raw_events_for_a_mapped_window() {
    let mut raw = [0u8; 32];
    raw[0] = 35;
    raw[8..10].copy_from_slice(&15u16.to_le_bytes());
    raw[16..20].copy_from_slice(&1u32.to_le_bytes());
    let mut release = raw;
    release[8..10].copy_from_slice(&16u16.to_le_bytes());
    let mut core = [0u8; 32];
    core[0] = 4;
    core[1] = 3;
    let mut key = raw;
    key[8..10].copy_from_slice(&13u16.to_le_bytes());
    let server = serve(&["XInputExtension"], vec![raw, core, key, release]);
    let log = unique("log");
    let x = server.client();
    clients::buttons(x, "journey-buttons", &log, false).expect("buttons");
    let requests = server.finish();

    assert_eq!(
        std::fs::read_to_string(&log).expect("log"),
        "ready\nraw press 1\ncore press 3\nrawkey press 1\nraw release 1\n"
    );
    let select = requests
        .iter()
        .find(|r| r.0 == XI && r.1 == 46)
        .expect("XISelectEvents");
    assert_eq!(word(&select.2, 0), ROOT);
    assert_eq!(
        &select.2[12..16],
        &[0, 0x80, 1, 0],
        "raw button press and release only"
    );
    assert!(requests.iter().any(|r| r.0 == 8), "the window is mapped");
}

#[test]
fn bare_hook_selects_raw_keys_and_never_maps() {
    let server = serve(&["XInputExtension"], vec![[0u8; 32]]);
    let log = unique("log");
    let x = server.client();
    clients::buttons(x, "journey-hook", &log, true).expect("buttons");
    let requests = server.finish();
    let select = requests
        .iter()
        .find(|r| r.0 == XI && r.1 == 46)
        .expect("XISelectEvents");

    assert_eq!(&select.2[12..16], &[0, 0xE0, 1, 0]);
    assert!(!requests.iter().any(|r| r.0 == 8), "a hook has no window");
}

#[test]
fn fixture_cleanup_survives_client_failure() {
    let dir;
    {
        let path = fifo();
        dir = path.parent().unwrap().to_owned();
        assert!(dir.is_dir());
        let client = std::panic::catch_unwind(|| {
            run(serve(&[], vec![]), &path, 0, |_| panic!("client failed"))
        });
        assert!(client.is_err());
    }

    assert!(!dir.exists());
}
