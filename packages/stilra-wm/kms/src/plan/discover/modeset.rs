//! The atomic properties of the initial modeset and what `--dry-run` prints about them.
use super::heads::{Choice, Planes};
use crate::plan::Result;
use std::io;
use stilra_sys_display::drm::{self, Properties};

/// The atomic properties the initial modeset commit sets, as (object, name, id, value).
pub(super) fn modeset_props(
    choice: &Choice<'_>,
    cp: &Properties,
    vrr: &crate::plan::vrr::Plan,
    planes: &Planes<'_>,
) -> Result<Vec<(u32, String, u32, u64)>> {
    let Choice {
        opts,
        connector,
        crtc,
        mode,
        ..
    } = *choice;
    let Planes {
        primary,
        color,
        cursor,
    } = planes;
    let mut props: Vec<(u32, String, u32, u64)> = Vec::new();
    let mut add = |obj: u32, p: &Properties, key: &str, v: u64| -> Result<()> {
        let prop = p
            .get(key)
            .ok_or_else(|| io::Error::other(format!("missing {key}")))?;
        props.push((obj, key.into(), prop.id, v));
        Ok(())
    };

    add(connector.id, &connector.properties, "CRTC_ID", crtc.into())?;

    for p in &color.settings {
        add(connector.id, &connector.properties, p.key, p.value)?;
    }

    add(crtc, cp, "ACTIVE", 1)?;
    add(crtc, cp, "MODE_ID", 0)?;

    if cp.contains_key(drm::VRR_ENABLED) {
        add(crtc, cp, drm::VRR_ENABLED, vrr.initial().into())?
    }

    for key in ["GAMMA_LUT", "DEGAMMA_LUT", "CTM"] {
        if !opts.dry && cp.contains_key(key) {
            add(crtc, cp, key, 0)?;
        }
    }

    for key in ["rotation", "alpha", "pixel blend mode", "zpos"] {
        let Some(p) = primary.properties.get(key) else {
            continue;
        };

        if p.flags & 4 != 0 {
            continue;
        } // immutable

        let value = match key {
            "rotation" => 1, // DRM_MODE_ROTATE_0
            "alpha" => 0xffff,
            "pixel blend mode" => {
                p.enums
                    .iter()
                    .find(|(_, n)| n == "Pre-multiplied")
                    .ok_or("missing default blend mode")?
                    .0
            }
            _ => *p.values.first().ok_or("missing zpos minimum")?,
        };

        add(primary.id, &primary.properties, key, value)?;
    }

    let (w, h) = (u64::from(mode.hdisplay), u64::from(mode.vdisplay));
    let mut place = |plane: &drm::Plane, w: u64, h: u64| -> Result<()> {
        for (k, v) in [
            ("FB_ID", 0),
            ("CRTC_ID", crtc.into()),
            ("SRC_X", 0),
            ("SRC_Y", 0),
            ("SRC_W", w << 16),
            ("SRC_H", h << 16),
            ("CRTC_X", 0),
            ("CRTC_Y", 0),
            ("CRTC_W", w),
            ("CRTC_H", h),
        ] {
            add(plane.id, &plane.properties, k, v)?
        }

        Ok(())
    };

    place(primary, w, h)?;

    if let Some(cursor) = cursor {
        let (cw, ch) = choice
            .card
            .cursor_size()
            .ok()
            .filter(|&(w, h)| (1..=1024).contains(&w) && (1..=1024).contains(&h))
            .unwrap_or((64, 64));
        place(cursor, cw, ch)?;
    }

    Ok(props)
}

/// Everything `--dry-run` prints about the chosen plan.
pub(super) fn print_dry_run(
    choice: &Choice<'_>,
    cp: &Properties,
    planes: &Planes<'_>,
    props: &[(u32, String, u32, u64)],
) -> Result<()> {
    let Choice {
        opts,
        card,
        name,
        pipe,
        mode,
        ..
    } = *choice;
    let Planes {
        primary,
        color,
        cursor,
    } = planes;
    color.print();
    crate::plan::rotation::print(
        name,
        crate::plan::rotation::configured(opts, name),
        primary.properties.get("rotation"),
    );
    crate::plan::print_dpms(cp.get("ACTIVE"));

    if opts.scanout {
        use crate::scanout::setup;
        let cursor_id = cursor.as_ref().map(|p| p.id);
        let device = setup::device_planes((card, &[]), pipe, primary.id, cursor_id, mode)?;
        setup::print(&device);
    }

    for (o, k, id, v) in props {
        card.scalar_property(*id)?;

        match k.as_str() {
            "HDR_OUTPUT_METADATA" | "Colorspace" | "max bpc" => {}
            "MODE_ID" => println!("{o} MODE_ID=<mode blob>"),
            "FB_ID" => println!(
                "{o} FB_ID=<{}>",
                if o == &primary.id {
                    "back buffer"
                } else {
                    "AR24 cursor"
                }
            ),
            _ => println!("{o} {k}={v}"),
        }
    }

    color.print_restore();
    crate::plan::matrix::print(cp, opts, color.hdr.is_some());

    Ok(())
}
