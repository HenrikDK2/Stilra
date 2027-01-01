//! What the pickers were last sent; the feed itself is `stilra-wm`'s
//! `capture/share/picker.rs`.

use crate::trace::OUTPUT_NAME;
use std::collections::{HashMap, HashSet};
use stilra_protocols::server::share::wm_share_picker_v1::{ToplevelState, WmSharePickerV1};
use stilra_share_protocol::picker::Outputs;
use wayland_server::protocol::wl_surface;
use wm_core_api::layout::Rect;

/// One toplevel as last sent to the pickers.
pub struct Toplevel {
    pub handle: u32,
    pub focus_serial: u32,
    pub app_id: String,
    pub title: String,
    pub workspace: u32,
    pub visible: bool,
    pub output: String,
    pub rect: Rect,
}

/// A toplevel's current picker data, borrowed: comparing it allocates nothing.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub handle: u32,
    pub focus_serial: u32,
    pub app_id: &'a str,
    pub title: &'a str,
    pub workspace: u32,
    pub visible: bool,
    pub output: &'a str,
    pub rect: Rect,
}

impl Toplevel {
    #[inline]
    pub fn matches(&self, view: &View<'_>) -> bool {
        self.handle == view.handle
            && self.focus_serial == view.focus_serial
            && self.app_id == view.app_id
            && self.title == view.title
            && self.workspace == view.workspace
            && self.visible == view.visible
            && self.output == view.output
            && self.rect == view.rect
    }
}

impl From<View<'_>> for Toplevel {
    fn from(view: View<'_>) -> Self {
        Self {
            handle: view.handle,
            focus_serial: view.focus_serial,
            app_id: view.app_id.to_owned(),
            title: view.title.to_owned(),
            workspace: view.workspace,
            visible: view.visible,
            output: view.output.to_owned(),
            rect: view.rect,
        }
    }
}

#[derive(Default)]
pub struct Pickers {
    pub objects: Vec<WmSharePickerV1>,
    pub sent: Vec<Toplevel>,
    pub sent_outputs: Outputs,
    pub sent_region: Option<(String, Rect)>,
    /// Region of the newest region session, output-local logical pixels.
    pub last_region: Option<(String, Rect)>,
    /// Keyboard focus as last seen, and the wm-wide focus counter.
    pub focused: Option<wl_surface::WlSurface>,
    pub focus_counter: u32,
    /// Scratch sets reused across `flush_share` passes.
    pub listed_ids: HashSet<u32>,
    pub slots: HashMap<u32, usize>,
}

pub fn send_region(object: &WmSharePickerV1, region: Option<&(String, Rect)>) {
    let (name, region) = region.map_or((OUTPUT_NAME, Rect::default()), |(name, rect)| {
        (name.as_str(), *rect)
    });
    object.last_region(
        name.into(),
        region.x,
        region.y,
        region.w as u32,
        region.h as u32,
    );
}

pub fn send_toplevel(object: &WmSharePickerV1, toplevel: &View<'_>) {
    let state = if toplevel.visible {
        ToplevelState::Visible
    } else {
        ToplevelState::OtherWorkspace
    };

    object.toplevel(
        toplevel.handle,
        toplevel.focus_serial,
        toplevel.app_id.to_owned(),
        toplevel.title.to_owned(),
        toplevel.workspace,
        state,
        toplevel.output.to_owned(),
        toplevel.rect.x,
        toplevel.rect.y,
        toplevel.rect.w as u32,
        toplevel.rect.h as u32,
        String::new(),
    );
}
