/// Capture options the Options popup edits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub stream_size: usize,
    pub hide_cursor: bool,
    pub frame_rate: usize,
    pub resize: bool,
    pub switchable: bool,
}

/// Whether the grid glides under the session's motion preference or jumps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glide {
    Smooth,
    Jump,
}

impl Glide {
    pub fn session() -> Self {
        if stilra_app::ScrollFeed::session_animates() {
            Self::Smooth
        } else {
            Self::Jump
        }
    }

    pub fn smooth(self) -> bool {
        self == Self::Smooth
    }
}
