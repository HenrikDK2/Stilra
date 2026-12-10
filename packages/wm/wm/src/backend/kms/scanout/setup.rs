//! Starts the planner and scanout: from device planes on KMS (`--scanout auto`), from
//! the fake model on headless (`--planes`, optionally `--kms-fake`).
use super::{Scanout, caps, kms_like};
use crate::{
    backend::kms::{Options, Plan, plan::Result},
    render::planes::{PlaneModel, Planner},
    state::State,
};

use stilra_sys_display::drm;

/// Reads every plane of `card` and models those of the CRTC at `pipe`.
pub(crate) fn device_planes(
    card: &drm::Card,
    pipe: u32,
    primary: u32,
    cursor: Option<u32>,
    mode: &drm::Mode,
) -> Result<caps::DevicePlanes> {
    let planes = card
        .plane_ids()?
        .into_iter()
        .map(|id| card.plane(id))
        .collect::<std::io::Result<Vec<_>>>()?;

    // Drivers without the cap report 64x64, the legacy cursor size.
    let cursor_size = card.cursor_size().unwrap_or((64, 64));
    let size = (i32::from(mode.hdisplay), i32::from(mode.vdisplay));

    caps::model(&planes, pipe, primary, cursor, cursor_size, size)
        .ok_or_else(|| "primary plane vanished".into())
}

/// Prints the scanout model for `--dry-run`.
pub(crate) fn print(device: &caps::DevicePlanes) {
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
    properties.insert("zpos".into(), property(zpos));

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
pub(crate) fn print_snapshot(text: &str) -> Result<()> {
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

impl Options {
    /// Starts the planner from `--planes` `model` (with `--kms-fake`: also a fake
    /// scanout) or, with `--scanout auto`, from the planes of the KMS output `plan`.
    pub(crate) fn start_planes(
        &mut self,
        state: &mut State,
        model: Option<PlaneModel>,
        plan: Option<&Plan>,
    ) -> Result<()> {
        if let Some(mut model) = model {
            if let Some(device) = self.fake.take() {
                kms_like(&mut model);
                state.scanout = Some(Scanout::fake(device, &model));
            }

            state.planes = Some(Planner::new(model));
            return Ok(());
        }

        let Some(plan) = plan.filter(|_| self.scanout || state.render.gpu.is_some()) else {
            return Ok(());
        };

        let device = device_planes(&plan.card, plan.pipe, plan.plane, plan.cursor, &plan.mode)?;
        state.scanout = Some(Scanout::new(device.planes, plan.crtc, &device.model));

        if self.scanout {
            state.planes = Some(Planner::new(device.model));
        }

        Ok(())
    }
}
