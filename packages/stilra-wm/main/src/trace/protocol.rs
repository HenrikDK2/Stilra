//! Trace records of the client convenience protocols (cursor shape, activation, icons).

use std::fmt;

pub enum ProtocolEvent {
    /// The pointer cursor changed to `shape`, drawn from an image of `size` with `hotspot`.
    CursorShape {
        shape: u32,
        size: (u32, u32),
        hotspot: (u32, u32),
    },
    /// The pointer shows a client cursor surface: sprite `size` and `hotspot` in output pixels,
    /// and the premultiplied ARGB `pixel` under the hotspot.
    CursorSurface {
        pixel: u32,
        size: (u32, u32),
        hotspot: (u32, u32),
    },
    /// The focused client asked for a pointer cursor: `shape` (cursor-shape),
    /// `surface` or `hidden` (`wl_pointer.set_cursor` with or without a surface).
    PointerCursor(&'static str),
    /// An activation request for toplevel `surface`: focused, or marked urgent.
    Activation { surface: u32, focus: bool },
    /// A security-context listener for sandbox app `app_id` started or stopped.
    SecurityContext { label: String, listening: bool },
    /// A client rang the system bell, for `surface` when it named one.
    Bell { surface: Option<u32> },
    /// A commit changed the content type of `surface`.
    ContentType {
        surface: u32,
        kind: crate::commit::hints::ContentKind,
    },
    /// Toplevel `surface` set an icon (`None` name and no sizes: icon removed).
    ToplevelIcon {
        surface: u32,
        name: Option<String>,
        sizes: Vec<i32>,
    },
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
                crate::handlers::cursor_shape::shape_name(*shape),
                size.0,
                size.1,
                hotspot.0,
                hotspot.1
            ),
            Self::CursorSurface {
                pixel,
                size,
                hotspot,
            } => write!(
                formatter,
                "cursor-surface size={}x{} hotspot={},{} pixel={pixel:08x}",
                size.0, size.1, hotspot.0, hotspot.1
            ),
            Self::PointerCursor(kind) => write!(formatter, "pointer-cursor {kind}"),
            Self::Activation { surface, focus } => write!(
                formatter,
                "activation surface={surface} {}",
                if *focus { "focus" } else { "urgent" }
            ),
            Self::SecurityContext { label, listening } => write!(
                formatter,
                "security-context {label} {}",
                if *listening { "listen" } else { "close" }
            ),
            Self::Bell { surface } => match surface {
                Some(surface) => write!(formatter, "bell surface={surface}"),
                None => write!(formatter, "bell surface=-"),
            },
            Self::ContentType { surface, kind } => {
                write!(formatter, "content-type surface={surface} {}", kind.name())
            }
            Self::ToplevelIcon {
                surface,
                name,
                sizes,
            } => {
                let sizes: Vec<String> = sizes.iter().map(i32::to_string).collect();

                write!(
                    formatter,
                    "toplevel-icon surface={surface} name={} sizes={}",
                    name.as_deref().unwrap_or("-"),
                    if sizes.is_empty() {
                        "-".into()
                    } else {
                        sizes.join(",")
                    }
                )
            }
        }
    }
}
