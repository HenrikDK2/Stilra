use super::target::{Kind, XRGB8888};
use std::fmt;

/// Name of the single output, as advertised by `wl_output.name`.
const OUTPUT_NAME: &str = "WM-1";

/// Why a capture session ended (`capture-stop reason=`).
#[derive(Clone, Copy)]
pub(crate) enum StopReason {
    Client,
    Error,
}

/// Capture events of the trace contract (`docs/phase1.md` `## Trace contract`).
pub(crate) enum CaptureEvent {
    Session {
        id: u32,
    },
    Format {
        id: u32,
        kind: Kind,
        width: i32,
        height: i32,
    },
    Frame {
        id: u32,
        seq: u64,
        rects: usize,
        width: i32,
        height: i32,
        copy_ns: u64,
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
            Self::Format {
                id,
                kind,
                width,
                height,
            } => {
                let fourcc = std::str::from_utf8(&XRGB8888).unwrap_or("????");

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
            } => {
                write!(out, "capture-frame id={id} seq={seq} rects={rects} ")?;
                write!(out, "crop={width}x{height} copy-ns={copy_ns}")
            }
            Self::Idle { id } => write!(out, "capture-idle id={id}"),
            Self::Busy { id } => write!(out, "capture-skip id={id} reason=busy"),
            Self::Stop { id, reason } => {
                let reason = match reason {
                    StopReason::Client => "client",
                    StopReason::Error => "error",
                };

                write!(out, "capture-stop id={id} reason={reason}")
            }
        }
    }
}
