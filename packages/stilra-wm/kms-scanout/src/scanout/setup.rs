//! Plane discovery for the scanout: device planes of a CRTC and the `--dry-run` /
//! `--kms-snapshot` reports of the plane model.
use super::caps;

use stilra_sys_display::drm;

/// The same type as the planning crate's result.
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Reads every plane of `card` but the `taken` ones of other monitors, and models those of
/// the CRTC at `pipe`.
pub fn device_planes(
    (card, taken): (&drm::Card, &[u32]),
    pipe: u32,
    primary: u32,
    cursor: Option<u32>,
    mode: &drm::Mode,
) -> Result<caps::DevicePlanes> {
    let planes = card
        .plane_ids()?
        .into_iter()
        // perf-ok: small fixed list (the overlay planes of the other monitors).
        .filter(|id| !taken.contains(id))
        .map(|id| card.plane(id))
        .collect::<std::io::Result<Vec<_>>>()?;

    // Drivers without the cap report 64x64, the legacy cursor size.
    let cursor_size = card.cursor_size().unwrap_or((64, 64));
    let size = (i32::from(mode.hdisplay), i32::from(mode.vdisplay));

    caps::model(&planes, pipe, primary, cursor, cursor_size, size)
        .ok_or_else(|| "primary plane vanished".into())
}

/// Prints the scanout model for `--dry-run`.
pub fn print(device: &caps::DevicePlanes) {
    for line in caps::describe(device) {
        println!("{line}");
    }
}

/// Parses one `--kms-snapshot` plane row:
/// `plane ID primary|overlay|cursor zpos=N [fence] FOURCC:MODIFIER...`.
fn snapshot_plane(fields: &[&str]) -> Result<drm::Plane> {
    let [id, kind, zpos, rest @ ..] = fields else {
        return Err("invalid snapshot plane".into());
    };

    let property = |value| drm::Property {
        id: 0,
        value,
        flags: 0,
        values: vec![],
        enums: vec![],
    };

    let kind = match *kind {
        "overlay" => 0,
        "primary" => 1,
        "cursor" => 2,
        _ => return Err("invalid snapshot plane type".into()),
    };

    let zpos = zpos
        .strip_prefix("zpos=")
        .ok_or("expected zpos=N")?
        .parse()?;

    let mut properties = drm::Properties::new();
    properties.insert("type".into(), property(kind));
    properties.insert(
        "zpos".into(),
        drm::Property {
            flags: 4,
            ..property(zpos)
        },
    );

    let mut modifiers = Vec::new();

    for field in rest {
        if *field == "fence" {
            properties.insert("IN_FENCE_FD".into(), property(u64::MAX));
            continue;
        }

        let (fourcc, modifier) = field.split_once(':').ok_or("expected FOURCC:MODIFIER")?;
        let code = u32::from_le_bytes(fourcc.as_bytes().try_into()?);
        let modifier = u64::from_str_radix(modifier.trim_start_matches("0x"), 16)?;
        modifiers.push((code, modifier));
    }

    Ok(drm::Plane {
        id: id.parse()?,
        crtc: 0,
        framebuffer: 0,
        possible_crtcs: 1,
        formats: modifiers.iter().map(|(code, _)| *code).collect(),
        modifiers,
        properties,
    })
}

/// Prints the scanout model of a saved plane list on a 5120x1440 output: plane rows
/// (see [`snapshot_plane`]) and an optional `cursor-size W H` row.
pub fn print_snapshot(text: &str) -> Result<()> {
    let mut planes = Vec::new();
    let mut cursor_size = (64, 64);

    for row in text.lines() {
        let fields: Vec<&str> = row.split_whitespace().collect();

        match fields.as_slice() {
            ["plane", plane @ ..] => planes.push(snapshot_plane(plane)?),
            ["cursor-size", width, height] => cursor_size = (width.parse()?, height.parse()?),
            _ => return Err("invalid snapshot plane row".into()),
        }
    }

    let kind = |plane: &&drm::Plane, value| plane.properties["type"].value == value;
    let primary = planes
        .iter()
        .find(|plane| kind(plane, 1))
        .ok_or("no primary plane")?;
    let cursor = planes
        .iter()
        .find(|plane| kind(plane, 2))
        .map(|plane| plane.id);

    let device = caps::model(&planes, 0, primary.id, cursor, cursor_size, (5120, 1440))
        .ok_or("primary plane missing")?;
    print(&device);

    Ok(())
}
