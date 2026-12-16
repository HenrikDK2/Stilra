//! Foreign-toplevel clients: what a subscriber is told and who may subscribe.

use super::*;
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
        s: &mut Self,
        _: &wm::ZwlrForeignToplevelManagerV1,
        e: wm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wm::Event::Toplevel { toplevel } = e {
            s.handles.push(toplevel);
        }
    }
    wayland_client::event_created_child!(Spy, wm::ZwlrForeignToplevelManagerV1, [
        0 => (wh::ZwlrForeignToplevelHandleV1, ()),
    ]);
}
impl Dispatch<wh::ZwlrForeignToplevelHandleV1, ()> for Spy {
    fn event(
        s: &mut Self,
        _: &wh::ZwlrForeignToplevelHandleV1,
        e: wh::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wh::Event::Title { title } = e {
            s.titles.push(title);
        }
    }
}
impl Dispatch<el::ExtForeignToplevelListV1, ()> for Spy {
    fn event(
        s: &mut Self,
        _: &el::ExtForeignToplevelListV1,
        e: el::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let el::Event::Toplevel { .. } = e {
            s.ext_handles += 1;
        }
    }
    wayland_client::event_created_child!(Spy, el::ExtForeignToplevelListV1, [
        0 => (eh::ExtForeignToplevelHandleV1, ()),
    ]);
}
delegate_noop!(Spy: ignore eh::ExtForeignToplevelHandleV1);
