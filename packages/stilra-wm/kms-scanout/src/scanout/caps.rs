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

fn zpos(plane: &drm::Plane) -> Option<u64> {
    plane.properties.get("zpos").map(|property| property.value)
}

fn neutral(plane: &drm::Plane) -> bool {
    let unchanged = |key, value| {
        plane
            .properties
            .get(key)
            .is_none_or(|property| property.value == value)
    };
    unchanged("rotation", 1) && unchanged("alpha", u64::from(u16::MAX))
}

fn overlays_above<'a>(
    planes: &'a [drm::Plane],
    primary: &drm::Plane,
    pipe: u32,
) -> Vec<(&'a drm::Plane, u64)> {
    // Modeset programs a mutable primary zpos to its minimum.
    let primary_zpos = primary.properties.get("zpos").and_then(|property| {
        if property.flags & 4 != 0 {
            Some(property.value)
        } else {
            property.values.first().copied()
        }
    });
    let mut overlays: Vec<_> = planes
        .iter()
        .filter_map(|plane| {
            let order = zpos(plane)?;
            (kind(plane) == Some(OVERLAY)
                && plane.possible_crtcs & pipe != 0
                && order > primary_zpos?
                && neutral(plane))
            .then_some((plane, order))
        })
        .collect();
    overlays.sort_unstable_by_key(|(plane, order)| (std::cmp::Reverse(*order), plane.id));
    // A single plane per level is enough to avoid relying on a driver's tie order.
    overlays.dedup_by_key(|(_, order)| *order);
    overlays.truncate(MAX_OVERLAYS);
    overlays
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
/// zpos, highest first. Only neutral planes with a proven position above primary qualify.
pub fn model(
    planes: &[drm::Plane],
    pipe: u32,
    primary: u32,
    cursor: Option<u32>,
    cursor_size: (u64, u64),
    max_size: (i32, i32),
) -> Option<DevicePlanes> {
    let bit = 1u32.checked_shl(pipe)?;
    let fence = |plane: &drm::Plane| plane.properties.contains_key("IN_FENCE_FD");
    let mut refused = Vec::new();

    let primary_plane = planes.iter().find(|plane| plane.id == primary)?;
    let overlays = overlays_above(planes, primary_plane, bit);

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

    for (index, (plane, _)) in overlays.into_iter().enumerate() {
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
        write!(text, " {fourcc}:{:#x}", format.modifier).expect("write to string");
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

#[cfg(test)]
#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn assigns_only_overlays_with_known_order_and_neutral_inherited_controls() {
    let plane = |id, kind, zpos, controls: &[(&str, u64)]| {
        let property = |value| drm::Property {
            id: 1,
            value,
            flags: 4,
            values: vec![],
            enums: vec![],
        };
        let mut properties = drm::Properties::new();
        properties.insert("type".into(), property(kind));
        if let Some(value) = zpos {
            properties.insert("zpos".into(), property(value));
        }

        for &(name, value) in controls {
            properties.insert(name.into(), property(value));
        }

        drm::Plane {
            id,
            crtc: 7,
            framebuffer: 0,
            possible_crtcs: 1,
            formats: vec![],
            modifiers: vec![],
            properties,
        }
    };
    let planes = [
        plane(20, 1, Some(1), &[]),
        plane(21, 0, Some(1), &[]),
        plane(22, 0, Some(4), &[]),
        plane(23, 0, Some(4), &[]),
        plane(24, 0, Some(5), &[("alpha", 30000)]),
        plane(25, 0, Some(6), &[("rotation", 2)]),
        plane(26, 0, None, &[]),
        plane(27, 0, Some(3), &[("alpha", 65535), ("rotation", 1)]),
    ];
    let planned = model(&planes, 0, 20, None, (64, 64), (1280, 720)).unwrap();
    assert_eq!(
        planned
            .planes
            .iter()
            .map(|plane| plane.id)
            .collect::<Vec<_>>(),
        [20, 22, 27]
    );
}
