//! Trace records of the client convenience protocols (cursor shape, activation, icons).

use std::fmt;

pub enum ProtocolEvent {
    /// The pointer cursor changed to `shape`, drawn from an image of `size` with `hotspot`.
    CursorShape {
        shape: u32,
        size: (u32, u32),
        hotspot: (u32, u32),
    },
    /// An activation request for toplevel `surface`: focused, or marked urgent.
    Activation { surface: u32, focus: bool },
}

impl fmt::Display for ProtocolEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CursorShape {
                shape,
                size,
                hotspot,
            } => write!(
                formatter,
                "cursor-shape {} size={}x{} hotspot={},{}",
                super::cursor_shape::shape_name(*shape),
                size.0,
                size.1,
                hotspot.0,
                hotspot.1
            ),
            Self::Activation { surface, focus } => write!(
                formatter,
                "activation surface={surface} {}",
                if *focus { "focus" } else { "urgent" }
            ),
        }
    }
}
