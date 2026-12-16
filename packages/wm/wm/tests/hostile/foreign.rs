//! Foreign-toplevel clients: what a subscriber is told and who may subscribe.

use super::*;
use stilra_test::Watchdog;
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1 as eh, ext_foreign_toplevel_list_v1 as el,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as wh, zwlr_foreign_toplevel_manager_v1 as wm,
};

#[derive(Default)]
pub struct Spy {
    pub titles: Vec<String>,
    pub ext_handles: usize,
    pub handles: Vec<wh::ZwlrForeignToplevelHandleV1>,
}
impl Dispatch<WlRegistry, GlobalListContents> for Spy {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wm::ZwlrForeignToplevelManagerV1, ()> for Spy {
    fn event(
        spy: &mut Self,
        _: &wm::ZwlrForeignToplevelManagerV1,
        event: wm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wm::Event::Toplevel { toplevel } = event {
            spy.handles.push(toplevel);
        }
    }
    wayland_client::event_created_child!(Spy, wm::ZwlrForeignToplevelManagerV1, [
        0 => (wh::ZwlrForeignToplevelHandleV1, ()),
    ]);
}
impl Dispatch<wh::ZwlrForeignToplevelHandleV1, ()> for Spy {
    fn event(
        spy: &mut Self,
        _: &wh::ZwlrForeignToplevelHandleV1,
        event: wh::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wh::Event::Title { title } = event {
            spy.titles.push(title);
        }
    }
}
impl Dispatch<el::ExtForeignToplevelListV1, ()> for Spy {
    fn event(
        spy: &mut Self,
        _: &el::ExtForeignToplevelListV1,
        event: el::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let el::Event::Toplevel { .. } = event {
            spy.ext_handles += 1;
        }
    }
    wayland_client::event_created_child!(Spy, el::ExtForeignToplevelListV1, [
        0 => (eh::ExtForeignToplevelHandleV1, ()),
    ]);
}
delegate_noop!(Spy: ignore eh::ExtForeignToplevelHandleV1);

/// A window titled `title` owned by a fresh client.
fn titled_window(comp: &Compositor, title: &str) -> (St, EventQueue<St>, Win) {
    let cv = comp.connect();
    let (gv, mut qv) = registry_queue_init::<St>(&cv).unwrap();
    let mut sv = St::default();
    let win = map(&gv, &mut qv, &mut sv);
    win.top.set_title(title.into());
    win.surface.commit();
    qv.roundtrip(&mut sv).unwrap();
    (sv, qv, win)
}

/// Binds the window manager protocol on a new connection and closes every window it lists.
fn spy_and_close(comp: &Compositor) -> Spy {
    let ca = comp.connect();
    let (ga, mut qa) = registry_queue_init::<Spy>(&ca).unwrap();
    let h = qa.handle();
    let mut spy = Spy::default();
    // A denied client is not even offered the global.
    let Ok(_manager) = ga.bind::<wm::ZwlrForeignToplevelManagerV1, _, _>(&h, 1..=3, ()) else {
        return spy;
    };
    qa.roundtrip(&mut spy).unwrap();
    qa.roundtrip(&mut spy).unwrap();

    for handle in &spy.handles {
        handle.close();
    }

    qa.roundtrip(&mut spy).unwrap();
    spy
}

/// A client that was not allowed to list windows learns nothing and controls nothing.
#[test]
fn wlr_manager_needs_the_window_list_permission() {
    let _w = Watchdog::start("wlr_denied", Duration::from_secs(120));
    let mut comp = Compositor::start("wlr-denied");
    let (mut sv, mut qv, _win) = titled_window(&comp, "bank-statement-secret");
    let spy = spy_and_close(&comp);
    qv.roundtrip(&mut sv).unwrap();
    comp.assert_alive();
    assert!(spy.handles.is_empty(), "handles for a denied client");
    assert!(
        spy.titles.is_empty(),
        "titles for a denied client: {:?}",
        spy.titles
    );
    assert!(!sv.closed, "a denied client closed a window");
}

/// Permission to list windows is not permission to control them.
#[test]
fn listing_clients_cannot_close_windows() {
    let _w = Watchdog::start("wlr_list_only", Duration::from_secs(120));
    let mut comp =
        Compositor::start_config("wlr-list-only", "screenshare {\n direct = allow\n}\n", &[]);
    let (mut sv, mut qv, _win) = titled_window(&comp, "visible-title");
    let spy = spy_and_close(&comp);
    qv.roundtrip(&mut sv).unwrap();
    comp.assert_alive();
    assert!(
        spy.titles.iter().any(|t| t == "visible-title"),
        "{:?}",
        spy.titles
    );
    assert!(!sv.closed, "a listing client closed a window");
}
