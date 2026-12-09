//! Shared output catalog and thumbnail models for screen sharing.

#[cfg(feature = "thumbnails")]
mod thumbnails;
#[cfg(feature = "thumbnails")]
pub use thumbnails::Thumbnails;

use std::ops::Deref;

/// Geometry and display mode from `wm_share_picker_v1.output`.
///
/// ```text
/// use stilra_share_protocol::picker::OutputMode;
///
/// let mode = OutputMode { width: 1920, height: 1080, ..OutputMode::default() };
/// assert!(!mode.ultrawide());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutputMode {
    /// Origin in the global logical layout.
    pub x: i32,
    pub y: i32,
    /// Dimensions in logical pixels.
    pub width: u32,
    pub height: u32,
    /// Scale numerator over 120.
    pub scale: u32,
    pub refresh_mhz: u32,
    pub hdr: bool,
}

impl OutputMode {
    pub fn ultrawide(self) -> bool {
        // A 16:9 mode can differ by one logical pixel after fractional scaling.
        u64::from(self.width) * 9 > (u64::from(self.height) + 1) * 16
    }
}

/// A named display in the picker.
///
/// ```text
/// use stilra_share_protocol::picker::{Output, OutputMode};
///
/// let output = Output::new("desk", OutputMode::default());
/// assert_eq!(output.name, "desk");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub mode: OutputMode,
    /// Native orientation as a wl_output.transform value.
    pub transform: u32,
}

impl Output {
    pub fn new(name: impl Into<String>, mode: OutputMode) -> Self {
        Self {
            name: name.into(),
            mode,
            transform: 0,
        }
    }
}

/// Output catalog in feed order. Updating a display keeps its position.
///
/// ```text
/// use stilra_share_protocol::picker::{Output, OutputMode, Outputs};
///
/// let mut outputs = Outputs::default();
/// outputs.set(Output::new("desk", OutputMode::default()));
/// assert_eq!(outputs.named("desk"), outputs.first());
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outputs(Vec<Output>);

impl Outputs {
    pub fn named(&self, name: &str) -> Option<&Output> {
        self.iter().find(|output| output.name == name)
    }

    pub fn set(&mut self, output: Output) {
        match self.0.iter_mut().find(|known| known.name == output.name) {
            Some(known) => *known = output,
            None => self.0.push(output),
        }
    }

    pub fn retain(&mut self, keep: impl FnMut(&Output) -> bool) {
        self.0.retain(keep);
    }

    pub fn remove(&mut self, name: &str) {
        self.retain(|output| output.name != name);
    }

    pub fn set_transform(&mut self, name: &str, transform: u32) {
        if let Some(output) = self.0.iter_mut().find(|output| output.name == name) {
            output.transform = transform;
        }
    }
}

impl Deref for Outputs {
    type Target = [Output];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// The source of a thumbnail.
///
/// ```text
/// use stilra_share_protocol::picker::ThumbnailSubject;
///
/// let subject = ThumbnailSubject::Output("desk".into());
/// assert_ne!(subject, ThumbnailSubject::Window(1));
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ThumbnailSubject {
    Window(u32),
    Output(String),
}
