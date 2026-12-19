//! Turns KMS plane properties into the planner's [`PlaneModel`].
use crate::planes::VideoColor;
use crate::planes::{Format, LINEAR, MAX_OVERLAYS, PlaneCaps, PlaneModel, Slot};
use stilra_sys_display::drm;
use wayland_protocols::wp::color_representation::v1::server::wp_color_representation_surface_v1::{
    Coefficients, Range,
};

/// drm/drm_fourcc.h `DRM_FORMAT_MOD_INVALID`: no explicit modifier.
const MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;

// drm/drm_mode.h plane `type` enum values.
const OVERLAY: u64 = 0;
const CURSOR: u64 = 2;

/// One hardware plane the scanout programs.
#[derive(Clone, Copy)]
pub struct KmsPlane {
    pub id: u32,
    pub slot: Slot,
    /// The plane has `IN_FENCE_FD`.
    pub fence: bool,
}

impl KmsPlane {
    pub fn name(&self) -> String {
        match self.slot {
            Slot::Primary => "primary".into(),
            Slot::Overlay(index) => format!("overlay{index}"),
            Slot::Cursor => "cursor".into(),
        }
    }
}

fn kind(plane: &drm::Plane) -> Option<u64> {
    plane.properties.get("type").map(|property| property.value)
}

fn zpos(plane: &drm::Plane) -> u64 {
    plane
        .properties
        .get("zpos")
        .map_or(0, |property| property.value)
}

/// Use the encoding and range already active on this plane.
fn video_color(plane: &drm::Plane) -> Option<VideoColor> {
    let active = |name| {
        let property = plane.properties.get(name)?;
        property
            .enums
            .iter()
            .find(|(value, _)| *value == property.value)
            .map(|(_, name)| name.as_str())
    };

    let matrix = match active(drm::COLOR_ENCODING)? {
        "ITU-R BT.601 YCbCr" => Coefficients::Bt601,
        "ITU-R BT.709 YCbCr" => Coefficients::Bt709,
        "ITU-R BT.2020 YCbCr" => Coefficients::Bt2020,
        _ => return None,
    };

    let range = match active(drm::COLOR_RANGE)? {
        "YCbCr limited range" => Range::Limited,
        "YCbCr full range" => Range::Full,
        _ => return None,
    };

    Some((matrix, range))
}

/// The plane blends premultiplied alpha: "pixel blend mode" is active as "Pre-multiplied".
fn premultiplied(plane: &drm::Plane) -> bool {
    plane
        .properties
        .get("pixel blend mode")
        .is_some_and(|property| {
            property
                .enums
                .iter()
                .any(|(value, name)| *value == property.value && name == "Pre-multiplied")
        })
}

/// Formats from `IN_FORMATS`, or the legacy list as LINEAR when the blob is missing.
/// Pairs without an explicit modifier cannot be matched to client buffers and go to
/// `refused`.
fn formats(plane: &drm::Plane, slot: Slot, refused: &mut Vec<(Slot, Format)>) -> Vec<Format> {
    let pairs: Vec<(u32, u64)> = if plane.modifiers.is_empty() {
        plane.formats.iter().map(|&code| (code, LINEAR)).collect()
    } else {
        plane.modifiers.clone()
    };

    let mut accepted = Vec::with_capacity(pairs.len());

    for (code, modifier) in pairs {
        let format = Format {
            fourcc: code.to_le_bytes(),
            modifier,
        };

        if modifier == MOD_INVALID {
            refused.push((slot, format));
        } else {
            accepted.push(format);
        }
    }

    accepted
}

/// The planes of one CRTC, as the planner sees them.
pub struct DevicePlanes {
    pub model: PlaneModel,
    pub planes: Vec<KmsPlane>,
}

/// Builds the model of the CRTC at `pipe` from all device planes.
///
/// `primary` and `cursor` are the planes output discovery chose. Overlays are sorted by
/// zpos, highest first; those below the primary plane (underlays) are left out.
pub fn model(
    planes: &[drm::Plane],
    pipe: u32,
    primary: u32,
    cursor: Option<u32>,
    cursor_size: (u64, u64),
    max_size: (i32, i32),
) -> Option<DevicePlanes> {
    let bit = 1u32.checked_shl(pipe)?;
    let usable = |plane: &&drm::Plane| plane.possible_crtcs & bit != 0;
    let fence = |plane: &drm::Plane| plane.properties.contains_key("IN_FENCE_FD");
    let mut refused = Vec::new();

    let primary_plane = planes.iter().find(|plane| plane.id == primary)?;
    let primary_zpos = zpos(primary_plane);

    let mut overlays: Vec<&drm::Plane> = planes
        .iter()
        .filter(usable)
        .filter(|plane| kind(plane) == Some(OVERLAY) && zpos(plane) >= primary_zpos)
        .collect();
    // plane ids are unique, so the key is a total order
    overlays.sort_unstable_by_key(|plane| (std::cmp::Reverse(zpos(plane)), plane.id));
    overlays.truncate(MAX_OVERLAYS);

    let mut kms_planes = vec![KmsPlane {
        id: primary,
        slot: Slot::Primary,
        fence: fence(primary_plane),
    }];

    let primary_caps = PlaneCaps {
        yuv: None,
        formats: formats(primary_plane, Slot::Primary, &mut refused),
        scale: false,
        max_size,
        shm: true,
        blend: false,
    };

    let mut overlay_caps = Vec::new();

    for (index, plane) in overlays.into_iter().enumerate() {
        let slot = Slot::Overlay(index as u8);

        kms_planes.push(KmsPlane {
            id: plane.id,
            slot,
            fence: fence(plane),
        });
        overlay_caps.push(PlaneCaps {
            yuv: video_color(plane),
            formats: formats(plane, slot, &mut refused),
            scale: true,
            max_size,
            shm: false,
            blend: premultiplied(plane),
        });
    }

    let cursor_plane = cursor
        .and_then(|id| planes.iter().find(|plane| plane.id == id))
        .filter(|plane| kind(plane) == Some(CURSOR));

    let cursor_caps = cursor_plane.map(|plane| {
        kms_planes.push(KmsPlane {
            id: plane.id,
            slot: Slot::Cursor,
            fence: fence(plane),
        });

        PlaneCaps {
            yuv: None,
            formats: formats(plane, Slot::Cursor, &mut refused),
            scale: false,
            max_size: (
                cursor_size.0.clamp(1, 1024) as i32,
                cursor_size.1.clamp(1, 1024) as i32,
            ),
            shm: false,
            blend: false,
        }
    });

    Some(DevicePlanes {
        model: PlaneModel {
            primary: primary_caps,
            overlays: overlay_caps,
            cursor: cursor_caps,
            rejected: refused,
            rejected_surfaces: Vec::new(),
            cursor_refused_frame: false,
            any_modifier: false,
        },
        planes: kms_planes,
    })
}

fn format_list(formats: &[Format]) -> String {
    use std::fmt::Write as _;

    let mut text = String::new();

    for format in formats {
        let fourcc = String::from_utf8_lossy(&format.fourcc);
        let _ = write!(text, " {fourcc}:{:#x}", format.modifier);
    }

    text
}

/// Human-readable model for `--dry-run`: one line per plane, then refused formats.
pub fn describe(device: &DevicePlanes) -> Vec<String> {
    let model = &device.model;
    let mut lines = Vec::new();

    for plane in &device.planes {
        let caps = match plane.slot {
            Slot::Primary => &model.primary,
            Slot::Overlay(index) => &model.overlays[usize::from(index)],
            Slot::Cursor => model
                .cursor
                .as_ref()
                .expect("cursor caps with cursor plane"),
        };

        let fence = if plane.fence { "fence" } else { "no-fence" };
        let (width, height) = caps.max_size;

        lines.push(format!(
            "scanout {}#{} {fence} max={width}x{height}{}",
            plane.name(),
            plane.id,
            format_list(&caps.formats)
        ));
    }

    for (slot, format) in &model.rejected {
        let name = device
            .planes
            .iter()
            .find(|plane| plane.slot == *slot)
            .map_or_else(String::new, KmsPlane::name);
        lines.push(format!("scanout refused {name}{}", format_list(&[*format])));
    }

    lines
}
