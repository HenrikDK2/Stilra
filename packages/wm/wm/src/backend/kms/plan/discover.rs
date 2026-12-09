use super::{FORMAT, Options, Plan, Result, connector_name, hz, select};
use std::io;
use stilra_sys::{
    device,
    drm::{self, Card, Properties},
};

impl Plan {
    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    #[expect(
        clippy::cognitive_complexity,
        reason = "quality backlog: simplify branches"
    )]
    pub fn discover(
        opts: &Options,
        mut open: impl FnMut(&std::path::Path) -> io::Result<Card>,
    ) -> Result<Option<Self>> {
        if !opts.dry
            && opts.named.iter().any(|output| {
                output.enabled
                    && output.transform != stilra_scale::Transform::Normal
                    && opts.output.as_ref().is_none_or(|name| *name == output.name)
            })
        {
            return Err("KMS output transforms require --dry-run".into());
        }

        for node in device::cards()? {
            if opts
                .card
                .as_ref()
                .is_some_and(|p| p != &node.node && Some(p.as_os_str()) != node.node.file_name())
            {
                continue;
            }

            if node.connectors.is_empty() {
                continue;
            }

            let card = match open(&node.node) {
                Ok(card) => card,
                Err(error) if !opts.dry && error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) if !opts.dry && opts.card.is_none() => {
                    stilra_log::warn!("kms", "skipping {}: {error}", node.node.display());
                    continue;
                }
                Err(error) => {
                    return Err(format!(
                        "{}: {error}; requires DRM seat access (video group)",
                        node.node.display()
                    )
                    .into());
                }
            };

            card.atomic()?;

            if !card.monotonic_timestamps()? {
                return Err("KMS requires monotonic presentation timestamps".into());
            }

            let res = card.resources()?;

            for id in res.connectors {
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

                let mut crtc = None;

                for encoder in std::iter::once(c.encoder)
                    .chain(c.encoders)
                    .filter(|e| *e != 0)
                {
                    let e = card.encoder(encoder)?;

                    if e.crtc_id != 0 {
                        crtc = Some(e.crtc_id);
                        break;
                    }

                    for (i, &id) in res.crtcs.iter().enumerate() {
                        if e.possible_crtcs & (1 << i) != 0 && card.crtc(id)?.mode_valid == 0 {
                            crtc = Some(id);
                            break;
                        }
                    }

                    if crtc.is_some() {
                        break;
                    }
                }

                let crtc = crtc.ok_or("no available CRTC")?;
                let pipe = res
                    .crtcs
                    .iter()
                    .position(|v| *v == crtc)
                    .ok_or("invalid CRTC")? as u32;
                let bit = 1 << pipe;
                let mut plane: Option<(drm::Plane, super::hdr::ConnectorPlan)> = None;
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
                        let color = super::hdr::ConnectorPlan::new(
                            opts.hdr_request(&name),
                            caps.as_mut(),
                            &c.properties,
                            &p.formats,
                            &opts.overrides,
                            opts.tuning.brightness,
                        );

                        if color.hdr.is_some()
                            || p.formats.contains(&FORMAT)
                                && plane.as_ref().is_none_or(|(_, plan)| plan.hdr.is_none())
                        {
                            plane = Some((p, color));
                        }
                    }
                }

                let (plane, color) = plane.ok_or("no usable primary plane format")?;
                let previous_metadata =
                    card.property_blob(&c.properties, drm::HDR_OUTPUT_METADATA)?;
                let cp = card.properties(crtc, drm::CRTC)?;
                let vrr = super::vrr::Plan::new(opts, &name, &c.properties, &cp);

                // Only `--dry-run` reports on stdout; a live re-plan (`stilra hdr`) is silent.
                if opts.dry {
                    println!(
                        "{} {name} {}x{}@{:.2}",
                        node.node.display(),
                        mode.hdisplay,
                        mode.vdisplay,
                        hz(&mode)
                    );
                    vrr.print();

                    if let Some(range) = caps.as_ref().and_then(|caps| caps.vrr.as_ref()) {
                        println!(
                            "EDID VRR range {}–{} Hz",
                            range.value.min_hz, range.value.max_hz
                        );
                    }
                }

                let mut props: Vec<(u32, String, u32, u64)> = Vec::new();
                let mut add = |obj: u32, p: &Properties, key: &str, v: u64| -> Result<()> {
                    let prop = p
                        .get(key)
                        .ok_or_else(|| io::Error::other(format!("missing {key}")))?;
                    props.push((obj, key.into(), prop.id, v));
                    Ok(())
                };

                add(id, &c.properties, "CRTC_ID", crtc.into())?;

                for p in &color.settings {
                    add(id, &c.properties, p.key, p.value)?;
                }

                add(crtc, &cp, "ACTIVE", 1)?;
                add(crtc, &cp, "MODE_ID", 0)?;

                if cp.contains_key(drm::VRR_ENABLED) {
                    add(crtc, &cp, drm::VRR_ENABLED, vrr.initial().into())?
                }

                for key in ["GAMMA_LUT", "DEGAMMA_LUT", "CTM"] {
                    if !opts.dry && cp.contains_key(key) {
                        add(crtc, &cp, key, 0)?;
                    }
                }

                for key in ["rotation", "alpha", "pixel blend mode", "zpos"] {
                    let Some(p) = plane.properties.get(key) else {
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

                    add(plane.id, &plane.properties, key, value)?;
                }

                let (w, h) = (u64::from(mode.hdisplay), u64::from(mode.vdisplay));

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

                if let Some(p) = &cursor {
                    for (k, v) in [
                        ("FB_ID", 0),
                        ("CRTC_ID", crtc.into()),
                        ("SRC_X", 0),
                        ("SRC_Y", 0),
                        ("SRC_W", 64 << 16),
                        ("SRC_H", 64 << 16),
                        ("CRTC_X", 0),
                        ("CRTC_Y", 0),
                        ("CRTC_W", 64),
                        ("CRTC_H", 64),
                    ] {
                        add(p.id, &p.properties, k, v)?
                    }
                }

                if opts.dry {
                    color.print();
                    super::rotation::print(
                        &name,
                        super::rotation::configured(opts, &name),
                        plane.properties.get("rotation"),
                    );
                    super::print_dpms(cp.get("ACTIVE"));

                    if opts.scanout {
                        use crate::backend::kms::scanout::setup;
                        let cursor_id = cursor.as_ref().map(|p| p.id);
                        let device = setup::device_planes(&card, pipe, plane.id, cursor_id, &mode)?;
                        setup::print(&device);
                    }

                    for (o, k, id, v) in &props {
                        card.scalar_property(*id)?;

                        match k.as_str() {
                            "HDR_OUTPUT_METADATA" | "Colorspace" | "max bpc" => {}
                            "MODE_ID" => println!("{o} MODE_ID=<mode blob>"),
                            "FB_ID" => println!(
                                "{o} FB_ID=<{}>",
                                if o == &plane.id {
                                    "back buffer"
                                } else {
                                    "AR24 cursor"
                                }
                            ),
                            _ => println!("{o} {k}={v}"),
                        }
                    }
                }

                if opts.dry {
                    color.print_restore();
                    super::matrix::print(&cp, opts, color.hdr.is_some());
                } else {
                    color.log(&name);
                }

                stilra_log::info!(
                    "kms",
                    device = node.node,
                    output = name,
                    size = (mode.hdisplay, mode.vdisplay),
                    refresh_hz = super::hz(&mode),
                    crtc = crtc,
                    cursor_plane = cursor.as_ref().map(|plane| plane.id),
                    "DRM mode selected"
                );
                return Ok(Some(Self {
                    card,
                    pipe,
                    connector: id,
                    name: name.clone(),
                    color,
                    previous_metadata,
                    crtc,
                    plane: plane.id,
                    cursor: cursor.map(|p| p.id),
                    mode,
                    vrr,
                    props,
                }));
            }
        }

        Ok(None)
    }
}
