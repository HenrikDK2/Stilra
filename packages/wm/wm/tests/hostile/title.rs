//! A title longer than one Wayland message must not disconnect the clients listing windows.

use super::foreign::Spy;
use super::*;
use std::time::Instant;
use stilra_test::Watchdog;
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1 as wm;

const LIMIT: usize = 1024;

#[test]
fn long_x11_title_is_truncated_for_toplevel_list_clients() {
    let _w = Watchdog::start("x11_title", Duration::from_secs(120));
    let mut comp = Compositor::start_config(
        "x11-title",
        "screenshare {\n direct = allow\n}\n",
        &["--xwayland", "on"],
    );
    let ca = comp.connect();
    let (ga, mut qa) = registry_queue_init::<Spy>(&ca).unwrap();
    let _m: wm::ZwlrForeignToplevelManagerV1 = ga.bind(&qa.handle(), 1..=3, ()).unwrap();
    let mut spy = Spy::default();
    qa.roundtrip(&mut spy).unwrap();

    let rt = comp.sandbox.join("runtime");
    let mut auth = None;
    for _ in 0..100 {
        auth = std::fs::read_dir(&rt)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("wm-X"));
        if auth.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let auth = auth.expect("x auth file");
    let name = auth.file_name().unwrap().to_string_lossy().to_string();
    let number: u32 = name[4..].split('-').next().unwrap().parse().unwrap();
    let cookie = stilra_fakes::x11::cookie(&std::fs::read(&auth).unwrap(), number);
    let x_window = std::thread::spawn(move || {
        let path = format!("/tmp/.X11-unix/X{number}");
        let mut x =
            stilra_fakes::x11::X::connect(std::path::Path::new(&path), &cookie).expect("x connect");
        let id = x.new_id();
        let root = x.root;
        x.create_window(id, root, (100, 100), 0x2, &[0xff0000])
            .unwrap();
        x.set_class(id, "audit").unwrap();
        // _NET_WM_NAME
        x.property(id, 39, 31, 8, "T".repeat(10_000).as_bytes())
            .unwrap();
        x.map(id).unwrap();
        x.sync().unwrap();
        std::thread::sleep(Duration::from_secs(8));
    });

    let start = Instant::now();
    let mut result = Ok(0);
    while start.elapsed() < Duration::from_secs(6) {
        result = qa.roundtrip(&mut spy);
        if result.is_err() || !spy.titles.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    comp.assert_alive();
    drop(x_window);
    assert!(
        result.is_ok(),
        "the listing client was disconnected by an X11 title"
    );
    assert!(
        spy.titles.iter().all(|t| t.len() <= LIMIT) && !spy.titles.is_empty(),
        "titles seen: {:?}",
        spy.titles.iter().map(String::len).collect::<Vec<_>>()
    );
}
