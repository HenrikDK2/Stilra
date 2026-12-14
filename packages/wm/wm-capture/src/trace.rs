use crate::target::Kind;

use std::fmt;
use wm_core::layout::Rect;

/// Default output name for traces without explicit output data.
pub const OUTPUT_NAME: &str = "WM-1";

/// Why a capture session ended (`capture-stop reason=`).
#[derive(Clone, Copy)]
pub enum StopReason {
    Client,
    User,
    Denied,
    Version,
    /// The captured toplevel or output is no longer available.
    SourceGone,
    Error,
}

/// Capture events of the trace contract (`docs/architecture/trace-contract.md`).
pub enum CaptureEvent {
    Session {
        id: u32,
    },
    /// A `wm_share_v1` portal session was created.
    Portal {
        id: u32,
        source: Label,
    },
    /// Session on one toplevel, named by its `ext_foreign_toplevel_handle_v1` identifier.
    ToplevelSession {
        id: u32,
        surface: u32,
        generation: u64,
    },
    Format {
        id: u32,
        kind: Kind,
        fourcc: [u8; 4],
        width: i32,
        height: i32,
    },
    Frame {
        id: u32,
        seq: u64,
        rects: usize,
        width: i32,
        height: i32,
        /// Main-thread time spent on the frame's copy.
        copy_ns: u64,
        /// Capture worker time; 0 when the copy ran on the main thread.
        worker_ns: u64,
    },
    Idle {
        id: u32,
    },
    Busy {
        id: u32,
    },
    Stop {
        id: u32,
        reason: StopReason,
    },
    /// The portal answered a direct client's consent dialog.
    Consent {
        id: u32,
        exe: String,
        answer: &'static str,
    },
}

impl fmt::Display for CaptureEvent {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Session { id } => {
                write!(
                    out,
                    "capture-session id={id} src=output:{OUTPUT_NAME} via=direct"
                )
            }
            Self::Portal { id, source } => {
                write!(out, "capture-session id={id} src={source} via=portal")
            }
            Self::ToplevelSession {
                id,
                surface,
                generation,
            } => {
                write!(
                    out,
                    "capture-session id={id} src=toplevel:{surface:08x}{generation:016x} via=direct"
                )
            }
            Self::Format {
                id,
                kind,
                fourcc,
                width,
                height,
            } => {
                let fourcc = std::str::from_utf8(fourcc).unwrap_or("????");

                let modifier = match kind {
                    Kind::Shm => "shm",
                    Kind::Dmabuf => "0x0",
                };

                write!(
                    out,
                    "capture-format id={id} fmt={fourcc} max={width}x{height} mod={modifier}"
                )
            }
            Self::Frame {
                id,
                seq,
                rects,
                width,
                height,
                copy_ns,
                worker_ns,
            } => {
                write!(out, "capture-frame id={id} seq={seq} rects={rects} ")?;
                write!(
                    out,
                    "crop={width}x{height} copy-ns={copy_ns} worker-ns={worker_ns}"
                )
            }
            Self::Idle { id } => write!(out, "capture-idle id={id}"),
            Self::Busy { id } => write!(out, "capture-skip id={id} reason=busy"),
            Self::Consent { id, exe, answer } => {
                write!(out, "capture-consent id={id} exe={exe} answer={answer}")
            }
            Self::Stop { id, reason } => {
                let reason = match reason {
                    StopReason::Client => "client",
                    StopReason::User => "user",
                    StopReason::Denied => "denied",
                    StopReason::Version => "version",
                    StopReason::SourceGone => "source-gone",
                    StopReason::Error => "error",
                };

                write!(out, "capture-stop id={id} reason={reason}")
            }
        }
    }
}

/// Source of a `capture-session` trace row.
pub enum Label {
    Output(String),
    Toplevel(u32),
    Region(Rect),
}

impl fmt::Display for Label {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output(name) => write!(out, "output:{name}"),
            Self::Toplevel(handle) => write!(out, "toplevel:{handle}"),
            Self::Region(r) => write!(out, "region:{},{},{},{}", r.x, r.y, r.w, r.h),
        }
    }
}
