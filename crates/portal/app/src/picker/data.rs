//! What `wm_share_picker_v1` listed: outputs, toplevels and the last region.
//! Pure data; `feed` fills it from protocol events.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Scale in 1/120 units.
    pub scale: u32,
    pub refresh_mhz: u32,
    pub hdr: bool,
}

impl Output {
    /// Wider than 16:9: offers the ultrawide parts.
    pub fn ultrawide(&self) -> bool {
        u64::from(self.width) * 9 > u64::from(self.height) * 16
    }

    /// Short caption: size and refresh rate.
    pub fn mode(&self) -> String {
        let hertz = (self.refresh_mhz + 500) / 1000;

        format!("{} × {} · {hertz} Hz", self.width, self.height)
    }
}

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
    pub outputs: Vec<Output>,
    pub toplevels: Vec<Toplevel>,
    pub last_region: Option<LastRegion>,
}

impl Catalog {
    pub fn set_output(&mut self, output: Output) {
        match self
            .outputs
            .iter_mut()
            .find(|known| known.name == output.name)
        {
            Some(known) => *known = output,
            None => self.outputs.push(output),
        }
    }

    pub fn remove_output(&mut self, name: &str) {
        self.outputs.retain(|output| output.name != name);
    }

    pub fn set_toplevel(&mut self, toplevel: Toplevel) {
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
        self.toplevels.retain(|toplevel| toplevel.handle != handle);
    }

    pub fn output(&self, name: &str) -> Option<&Output> {
        self.outputs.iter().find(|output| output.name == name)
    }

    pub fn toplevel(&self, handle: u32) -> Option<&Toplevel> {
        self.toplevels
            .iter()
            .find(|toplevel| toplevel.handle == handle)
    }
}
