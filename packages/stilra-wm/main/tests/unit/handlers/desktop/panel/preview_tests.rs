//! A trusted panel's preview request over the wire: the handle it names was created by this
//! crate, and `wm_capture_proto` opens the stream.

use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use stilra_journey::testing::PassHarness;
use stilra_protocols::client::panel::wm_panel_v1::WmPanelV1;
use stilra_protocols::client::share::wm_share_session_v1::WmShareSessionV1;
use stilra_wlclient::noop_core;
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface;
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1 as WlrHandle;
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1::{
    self as wlr_manager, ZwlrForeignToplevelManagerV1 as WlrManager,
};
use wm_capture_model::stream::Purpose;
use wm_core::layout::Rect;
use wm_shell_proto::foreign_toplevel::ForeignToplevelState as _;
use wm_state::State;

#[derive(Default)]
struct Panel {
    globals: BTreeMap<String, u32>,
    handles: Vec<WlrHandle>,
}

stilra_journey::testing::peer::record_globals!(Panel);
noop_core!(
    Panel: WlCompositor, WlSurface, XdgWmBase, XdgSurface, XdgToplevel, WlrHandle, WmPanelV1,
    WmShareSessionV1
);

impl Dispatch<WlrManager, ()> for Panel {
    fn event(
        state: &mut Self,
        _: &WlrManager,
        event: wlr_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wlr_manager::Event::Toplevel { toplevel } = event {
            state.handles.push(toplevel);
        }
    }

    wayland_client::event_created_child!(Panel, WlrManager, [
        wlr_manager::EVT_TOPLEVEL_OPCODE => (WlrHandle, ()),
    ]);
}

#[stilra_unit::test]
fn a_trusted_panel_preview_of_a_live_handle_starts_a_stream() {
    let (harness, _first) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let handle = display.handle();
    let (server, client) = UnixStream::pair().unwrap();
    // The peer stands in for the panel wm launched: no companion runs in this harness.
    let mut origin = wm_capture_ops::policy::Origin::new(&server, &state.consent.policy);
    origin.identify_panel(origin.pid);
    origin.pid = state.session.programs.panel_pid();
    handle
        .clone()
        .insert_client(server, std::sync::Arc::new(origin))
        .unwrap();
    let mut panel = stilra_journey::testing::peer::Peer::<Panel>::new(client);
    let mut pump = |p: &mut stilra_journey::testing::peer::Peer<Panel>, s: &mut State| {
        p.dispatch();
        display.dispatch_clients(s).unwrap();
        display.flush_clients().unwrap();
        p.dispatch();
    };
    pump(&mut panel, &mut state);

    let q = panel.queue.handle();
    let surface = panel.bind_default::<WlCompositor>().create_surface(&q, ());
    let xdg = panel
        .bind_default::<XdgWmBase>()
        .get_xdg_surface(&surface, &q, ());
    let _toplevel = xdg.get_toplevel(&q, ());
    let _manager: WlrManager = panel.bind(3);
    let bar: WmPanelV1 = panel.bind(10);
    pump(&mut panel, &mut state);

    let window = &mut state.surfaces[0];
    window.mapped = true;
    window.image.w = 64;
    window.image.h = 32;
    window.rect = Some(Rect::new(0, 0, 64, 32));
    let id = window.id;
    state.model.insert_with_geometry(id, None, None);
    state.shell.foreign.dirty = true;
    state.flush_foreign(&handle);
    pump(&mut panel, &mut state);

    let toplevel = panel.probe.handles[0].id().protocol_id();
    let _session = bar.preview(toplevel, 320, 200, &q, ());
    pump(&mut panel, &mut state);

    assert_eq!(state.capture.streams.len(), 1);
    assert!(state.capture.streams[0].purpose == Purpose::Preview);
}
