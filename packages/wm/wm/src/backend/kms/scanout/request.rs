//! Plane property assignments of one atomic request, kept device-free so headless runs
//! can build, test and trace the exact request KMS would commit.
use super::caps::KmsPlane;
use wm_core::layout::Rect;

/// The plane properties scanout sets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Prop {
    FbId,
    CrtcId,
    SrcX,
    SrcY,
    SrcW,
    SrcH,
    CrtcX,
    CrtcY,
    CrtcW,
    CrtcH,
    InFenceFd,
}

impl Prop {
    pub(crate) const ALL: [Self; 11] = [
        Self::FbId,
        Self::CrtcId,
        Self::SrcX,
        Self::SrcY,
        Self::SrcW,
        Self::SrcH,
        Self::CrtcX,
        Self::CrtcY,
        Self::CrtcW,
        Self::CrtcH,
        Self::InFenceFd,
    ];

    /// The KMS property name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::FbId => "FB_ID",
            Self::CrtcId => "CRTC_ID",
            Self::SrcX => "SRC_X",
            Self::SrcY => "SRC_Y",
            Self::SrcW => "SRC_W",
            Self::SrcH => "SRC_H",
            Self::CrtcX => "CRTC_X",
            Self::CrtcY => "CRTC_Y",
            Self::CrtcW => "CRTC_W",
            Self::CrtcH => "CRTC_H",
            Self::InFenceFd => "IN_FENCE_FD",
        }
    }
}

/// One property value of one plane.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Assignment {
    pub plane: u32,
    pub prop: Prop,
    pub value: u64,
}

/// What one plane shows in a frame.
pub(crate) struct Shown {
    pub fb: u32,
    /// Buffer pixels shown, in buffer coordinates.
    pub source: Rect,
    /// Destination on the CRTC.
    pub destination: Rect,
    /// Sync file the kernel waits on before latching the buffer.
    pub fence: Option<i32>,
}

/// KMS source coordinates are 16.16 fixed point.
fn fixed(value: i32) -> u64 {
    (value.max(0) as u64) << 16
}

/// Appends the assignments that show `shown` on `plane`, or disable it.
pub(crate) fn push_plane(
    out: &mut Vec<Assignment>,
    plane: &KmsPlane,
    crtc: u32,
    shown: Option<&Shown>,
) {
    let mut set = |prop, value| {
        out.push(Assignment {
            plane: plane.id,
            prop,
            value,
        });
    };

    let Some(shown) = shown else {
        set(Prop::FbId, 0);
        set(Prop::CrtcId, 0);
        push_fence(out, plane, None);
        return;
    };

    let source = shown.source;
    let destination = shown.destination;

    set(Prop::FbId, shown.fb.into());
    set(Prop::CrtcId, crtc.into());
    set(Prop::SrcX, fixed(source.x));
    set(Prop::SrcY, fixed(source.y));
    set(Prop::SrcW, fixed(source.w));
    set(Prop::SrcH, fixed(source.h));
    set(Prop::CrtcX, destination.x as i64 as u64);
    set(Prop::CrtcY, destination.y as i64 as u64);
    set(Prop::CrtcW, destination.w.max(0) as u64);
    set(Prop::CrtcH, destination.h.max(0) as u64);

    push_fence(out, plane, shown.fence);
}

/// Sets or clears `IN_FENCE_FD`. Backends reuse one request across frames, so a plane
/// without a fence this frame must be reset to -1.
pub(crate) fn push_fence(out: &mut Vec<Assignment>, plane: &KmsPlane, fence: Option<i32>) {
    if plane.fence {
        out.push(Assignment {
            plane: plane.id,
            prop: Prop::InFenceFd,
            value: fence.map_or(NO_FENCE, |fd| fd as u64),
        });
    }
}

/// `IN_FENCE_FD` value -1: no fence.
const NO_FENCE: u64 = u64::MAX;

/// The request as one trace line: `name#id:PROP=value,...` per plane. Fence descriptor
/// numbers vary between runs, so a fence shows as `fence`.
pub(crate) fn describe(request: &[Assignment], planes: &[KmsPlane]) -> String {
    use std::fmt::Write;

    let mut text = String::new();
    let mut last_plane = None;

    for assignment in request {
        if last_plane == Some(assignment.plane) {
            text.push(',');
        } else {
            let name = planes
                .iter()
                .find(|plane| plane.id == assignment.plane)
                .map_or_else(String::new, KmsPlane::name);
            let _ = write!(text, " {name}#{}:", assignment.plane);
            last_plane = Some(assignment.plane);
        }

        let _ = match assignment.prop {
            Prop::InFenceFd if assignment.value != NO_FENCE => write!(text, "IN_FENCE_FD=fence"),
            prop => write!(text, "{}={}", prop.name(), assignment.value as i64),
        };
    }

    text
}

pub(super) fn profile_refusal(scanout: &super::Scanout, current: u64) -> super::Refused {
    let refusal = scanout.culprit();
    stilra_trace::profile::instant!(
        "kms-test-refused-plane",
        [
            current.wrapping_add(1),
            scanout
                .plane(refusal.0)
                .map_or(0, |plane| u64::from(plane.id)),
            u64::from(u32::from_le_bytes(refusal.1.fourcc)),
            refusal.1.modifier,
        ]
    );

    refusal
}
