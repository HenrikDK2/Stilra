//! What `wm_share_picker_v1` listed: outputs, toplevels and the last region.
//! Pure data; `feed` fills it from protocol events.

use stilra_share_protocol::picker::{Output, Outputs};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Visible,
    OtherWorkspace,
    Minimized,
}

impl Visibility {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Visible => "Visible",
            Self::OtherWorkspace => "Other workspace",
            Self::Minimized => "Minimized",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toplevel {
    pub handle: u32,
    pub focus_serial: u32,
    pub app_id: String,
    pub title: String,
    pub workspace: u32,
    pub state: Visibility,
    pub output: String,
    /// Output-local logical rectangle; zero size when not visible.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Matching exclude rule name; empty when capturable.
    pub excluded_by: String,
}

impl Toplevel {
    pub fn excluded(&self) -> bool {
        !self.excluded_by.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastRegion {
    pub output: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
pub struct Catalog {
    pub outputs: Outputs,
    toplevels: Vec<Toplevel>,
    pub(crate) order: std::cell::RefCell<Option<super::model::WindowOrder>>,
    pub last_region: Option<LastRegion>,
}

impl Catalog {
    pub fn toplevels(&self) -> &[Toplevel] {
        &self.toplevels
    }

    pub fn set_toplevel(&mut self, toplevel: Toplevel) {
        self.order.get_mut().take();
        let known = self
            .toplevels
            .iter_mut()
            .find(|known| known.handle == toplevel.handle);

        match known {
            Some(known) => *known = toplevel,
            None => self.toplevels.push(toplevel),
        }
    }

    pub fn remove_toplevel(&mut self, handle: u32) {
        self.order.get_mut().take();
        self.toplevels.retain(|toplevel| toplevel.handle != handle);
    }

    pub fn output(&self, name: &str) -> Option<&Output> {
        self.outputs.named(name)
    }

    pub fn toplevel(&self, handle: u32) -> Option<&Toplevel> {
        self.toplevels
            .iter()
            .find(|toplevel| toplevel.handle == handle)
    }
}
