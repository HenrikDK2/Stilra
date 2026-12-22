mod modeset;

use super::{FORMAT, Options, Plan, Result, connector_name, select};
use modeset::{modeset_props, print_dry_run};
use std::{io, path::Path};
use stilra_sys_display::{
    device,
    drm::{self, Card, Connector, Mode, Resources},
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
            output.enabled != Some(false)
                && output
                    .transform
                    .is_some_and(|t| t != stilra_scale::Transform::Normal)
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
            if u32::try_from(i)
                .ok()
                .and_then(|shift| 1u32.checked_shl(shift))
                .is_some_and(|bit| e.possible_crtcs & bit != 0)
                && card.crtc(id)?.mode_valid == 0
            {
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
    let bit = 1u32.checked_shl(pipe).ok_or("CRTC pipe out of range")?;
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
