//! What the compositor records about itself: map deadlines, slow frames, profile capture
//! requests and the background issue report. No `State`.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod capture;
pub mod issue;
pub mod mapping;

use mapping::Mapping;
use wm_view_model::slow_frames::Frames;

/// What the compositor records about itself.
pub struct Diagnostics {
    pub mapping: Mapping,
    pub frames: Frames,
    pub capture: capture::Capture,
    pub issue: issue::Worker,
    /// Test runs stretch their time limits by this factor.
    pub time_scale: u32,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            mapping: Default::default(),
            frames: Default::default(),
            capture: Default::default(),
            issue: Default::default(),
            time_scale: 1,
        }
    }
}
