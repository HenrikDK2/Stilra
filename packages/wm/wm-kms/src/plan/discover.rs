use super::{FORMAT, Options, Plan, Result, connector_name, select};
use std::{io, path::Path};
use stilra_sys_display::{
    device,
    drm::{self, Card, Connector, Mode, Properties, Resources},
};

/// The planes a connector's CRTC drives: the primary plane with its color plan, and an
/// optional cursor plane.
struct Planes {
    primary: drm::Plane,
    color: super::hdr::ConnectorPlan,
    cursor: Option<drm::Plane>,
}

/// What discovery has chosen for one connector so far.
struct Choice<'a> {
    opts: &'a Options,
    card: &'a Card,
    connector: &'a Connector,
    name: &'a str,
    crtc: u32,
    pipe: u32,
    mode: &'a Mode,
}

/// Rejects output transforms outside `--dry-run`, which the live path cannot apply yet.
fn reject_live_transforms(opts: &Options) -> Result<()> {
    if !opts.dry
        && opts.named.iter().any(|output| {
            output.enabled
                && output.transform != stilra_scale::Transform::Normal
                && opts.output.as_ref().is_none_or(|name| *name == output.name)
        })
    {
        return Err("KMS output transforms require --dry-run".into());
    }

    Ok(())
}

/// Opens a card node; `None` skips it, an error aborts discovery.
fn open_card(
    opts: &Options,
    path: &Path,
    open: &mut impl FnMut(&Path) -> io::Result<Card>,
) -> Result<Option<Card>> {
    match open(path) {
        Ok(card) => Ok(Some(card)),
        Err(error) if !opts.dry && error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if !opts.dry && opts.card.is_none() => {
            stilra_log::warn!("kms", "skipping {}: {error}", path.display());
            Ok(None)
        }
        Err(error) => Err(format!(
            "{}: {error}; requires DRM seat access (video group)",
            path.display()
        )
        .into()),
    }
}

/// The CRTC already driving the connector, else the first free one an encoder can use.
fn find_crtc(card: &Card, res: &Resources, connector: &Connector) -> Result<u32> {
    for encoder in std::iter::once(connector.encoder)
        .chain(connector.encoders.iter().copied())
        .filter(|e| *e != 0)
    {
        let e = card.encoder(encoder)?;

        if e.crtc_id != 0 {
            return Ok(e.crtc_id);
        }

        for (i, &id) in res.crtcs.iter().enumerate() {
            if e.possible_crtcs & (1 << i) != 0 && card.crtc(id)?.mode_valid == 0 {
                return Ok(id);
            }
        }
    }

    Err("no available CRTC".into())
}

/// Picks the primary plane (preferring one that carries HDR) and the cursor plane.
fn find_planes(
    choice: &Choice<'_>,
    caps: &mut Option<stilra_display::Capabilities>,
) -> Result<Planes> {
    let Choice {
        opts,
        card,
        connector,
        name,
        crtc,
        pipe,
        ..
    } = *choice;
    let bit = 1 << pipe;
    let mut primary: Option<(drm::Plane, super::hdr::ConnectorPlan)> = None;
    let mut cursor = None;

    for id in card.plane_ids()? {
        let p = card.plane(id)?;

        if p.possible_crtcs & bit != 0
            && (p.crtc == 0 || p.crtc == crtc)
            && p.formats.contains(&u32::from_le_bytes(*b"AR24"))
            && p.properties.get("type").is_some_and(|v| v.value == 2)
        {
            cursor = Some(p);
            continue;
        }

        if p.possible_crtcs & bit != 0
            && (p.crtc == 0 || p.crtc == crtc)
            && p.properties.get("type").is_some_and(|v| v.value == 1)
        {
            let mut color = super::hdr::ConnectorPlan::new(
                opts.hdr_request(name),
                caps.as_mut(),
                &connector.properties,
                &p.formats,
                &opts.overrides,
                opts.tuning.brightness,
            );

            if let Some(hdr) = color.hdr.as_mut() {
                super::plan_white(hdr, name);
            }

            if color.hdr.is_some()
                || p.formats.contains(&FORMAT)
                    && primary.as_ref().is_none_or(|(_, plan)| plan.hdr.is_none())
            {
                primary = Some((p, color));
            }
        }
    }

    let (primary, color) = primary.ok_or("no usable primary plane format")?;

    Ok(Planes {
        primary,
        color,
        cursor,
    })
}

/// The atomic properties the initial modeset commit sets, as (object, name, id, value).
fn modeset_props(
    choice: &Choice<'_>,
    cp: &Properties,
    vrr: &super::vrr::Plan,
    planes: &Planes,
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
        place(cursor, 64, 64)?;
    }

    Ok(props)
}

/// Everything `--dry-run` prints about the chosen plan.
fn print_dry_run(
    choice: &Choice<'_>,
    cp: &Properties,
    planes: &Planes,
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
    super::rotation::print(
        name,
        super::rotation::configured(opts, name),
        primary.properties.get("rotation"),
    );
    super::print_dpms(cp.get("ACTIVE"));

    if opts.scanout {
        use crate::scanout::setup;
        let cursor_id = cursor.as_ref().map(|p| p.id);
        let device = setup::device_planes(card, pipe, primary.id, cursor_id, mode)?;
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
    super::matrix::print(cp, opts, color.hdr.is_some());

    Ok(())
}

impl Plan {
    pub fn discover(
        opts: &Options,
        mut open: impl FnMut(&Path) -> io::Result<Card>,
    ) -> Result<Option<Self>> {
        reject_live_transforms(opts)?;

        for node in device::cards()? {
            let named_elsewhere = opts
                .card
                .as_ref()
                .is_some_and(|p| p != &node.node && Some(p.as_os_str()) != node.node.file_name());

            if named_elsewhere || node.connectors.is_empty() {
                continue;
            }

            let Some(card) = open_card(opts, &node.node, &mut open)? else {
                continue;
            };

            card.atomic()?;

            if !card.monotonic_timestamps()? {
                return Err("KMS requires monotonic presentation timestamps".into());
            }

            let res = card.resources()?;

            for &id in &res.connectors {
                let c = card.connector(id)?;

                if c.connection != 1 || (!opts.dry && c.modes.is_empty()) {
                    continue;
                }

                let name = connector_name(&c);

                if opts.output.as_ref().is_some_and(|n| n != &name) {
                    continue;
                }

                // EDID is best-effort: a hostile or quirky sink must not abort discovery.
                let mut caps = c.edid.as_deref().and_then(|bytes| {
                    stilra_display::parse(bytes)
                        .inspect_err(|error| {
                            stilra_log::warn!("kms", "{name}: ignoring unparsable EDID: {error}")
                        })
                        .ok()
                });
                let mode = select(&c.modes, caps.as_ref(), opts.mode.as_deref())?;

                if !(5..=8192).contains(&mode.hdisplay) || !(5..=8192).contains(&mode.vdisplay) {
                    return Err("mode exceeds compositor output size range".into());
                }

                let crtc = find_crtc(&card, &res, &c)?;
                let pipe = res
                    .crtcs
                    .iter()
                    .position(|v| *v == crtc)
                    .ok_or("invalid CRTC")? as u32;
                let choice = Choice {
                    opts,
                    card: &card,
                    connector: &c,
                    name: &name,
                    crtc,
                    pipe,
                    mode: &mode,
                };
                let planes = find_planes(&choice, &mut caps)?;
                let previous_metadata =
                    card.property_blob(&c.properties, drm::HDR_OUTPUT_METADATA)?;
                let cp = card.properties(crtc, drm::CRTC)?;
                let vrr = super::vrr::Plan::new(opts, &name, &c.properties, &cp);

                // Only `--dry-run` reports on stdout; a live re-plan (`stilra hdr`) is silent.
                if opts.dry {
                    super::report::print_mode(&node.node, &name, &mode, &vrr, caps.as_ref());
                }

                let props = modeset_props(&choice, &cp, &vrr, &planes)?;

                if opts.dry {
                    print_dry_run(&choice, &cp, &planes, &props)?;
                } else {
                    planes.color.log(&name);
                }

                stilra_log::info!(
                    "kms",
                    device = node.node,
                    output = name,
                    size = (mode.hdisplay, mode.vdisplay),
                    refresh_hz = super::hz(&mode),
                    crtc = crtc,
                    cursor_plane = planes.cursor.as_ref().map(|plane| plane.id),
                    "DRM mode selected"
                );
                return Ok(Some(Self {
                    card,
                    pipe,
                    connector: id,
                    name,
                    color: planes.color,
                    previous_metadata,
                    crtc,
                    plane: planes.primary.id,
                    cursor: planes.cursor.map(|p| p.id),
                    mode,
                    vrr,
                    props,
                }));
            }
        }

        Ok(None)
    }
}
