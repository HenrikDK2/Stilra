use super::{FORMAT, Options, Plan, Result, connector_name, hz, readable_inputs, select};
use std::io;
use wm_sys::{
    device,
    drm::{self, Card, Properties},
};

impl Plan {
    pub fn discover(opts: &Options) -> Result<Self> {
        let policy = opts.vrr.as_deref().unwrap_or("fullscreen");
        if !matches!(policy, "fullscreen" | "always" | "off") {
            return Err("expected --vrr off|fullscreen|always".into());
        }
        let input_check = readable_inputs(opts.dry).map(drop);
        let dry_input_check = if opts.dry {
            input_check
        } else {
            input_check?;
            device::vt::Console::check()?;
            Ok(())
        };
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
            let card = Card::open(&node.node, !opts.dry).map_err(|e| {
                format!(
                    "{}: {e}; requires DRM seat access (video group)",
                    node.node.display()
                )
            })?;
            card.atomic()?;
            if !card.monotonic_timestamps()? {
                return Err("KMS requires monotonic presentation timestamps".into());
            }
            let res = card.resources()?;
            for id in res.connectors {
                let c = card.connector(id)?;
                if c.connection != 1 {
                    continue;
                }
                let name = connector_name(&c);
                if opts.output.as_ref().is_some_and(|n| n != &name) {
                    continue;
                }
                let caps = c.edid.as_deref().map(wm_display::parse).transpose()?;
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
                let mut plane = None;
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
                        && p.formats.contains(&FORMAT)
                        && p.properties.get("type").is_some_and(|v| v.value == 1)
                    {
                        plane = Some(p);
                    }
                }
                let plane = plane.ok_or("no XRGB8888 primary plane")?;
                let cp = card.properties(crtc, drm::CRTC)?;
                let floor = if c
                    .properties
                    .get(drm::VRR_CAPABLE)
                    .is_some_and(|p| p.value != 0)
                    && cp.contains_key(drm::VRR_ENABLED)
                {
                    caps.as_ref()
                        .and_then(|c| c.vrr.as_ref())
                        .filter(|f| {
                            hz(&mode) + 0.5 >= f64::from(f.value.min_hz)
                                && hz(&mode) - 0.5 <= f64::from(f.value.max_hz)
                        })
                        .map_or(0, |f| f.value.min_hz)
                } else {
                    0
                };
                println!(
                    "{} {name} {}x{}@{:.2} XR24; VRR {policy}, floor {floor} Hz, initially off",
                    node.node.display(),
                    mode.hdisplay,
                    mode.vdisplay,
                    hz(&mode)
                );
                let mut props: Vec<(u32, String, u32, u64)> = Vec::new();
                let mut add = |obj: u32, p: &Properties, key: &str, v: u64| -> Result<()> {
                    let prop = p
                        .get(key)
                        .ok_or_else(|| io::Error::other(format!("missing {key}")))?;
                    props.push((obj, key.into(), prop.id, v));
                    Ok(())
                };
                add(id, &c.properties, "CRTC_ID", crtc.into())?;
                let hdr_metadata = if opts.hdr {
                    let caps = caps
                        .as_ref()
                        .ok_or("HDR requires EDID and a PQ 10-bit pixel pipeline")?;
                    Some(wm_display::hdr_output_metadata(
                        caps,
                        wm_display::Eotf::Pq,
                        &Default::default(),
                    )?)
                } else {
                    None
                };
                let colorspace = if opts.hdr {
                    c.properties
                        .get("Colorspace")
                        .and_then(|p| p.enums.iter().find(|(_, n)| n == "BT2020_RGB"))
                        .ok_or("connector lacks BT2020_RGB")?
                        .0
                } else {
                    0
                };
                for (key, v) in [
                    ("HDR_OUTPUT_METADATA", 0),
                    ("Colorspace", colorspace),
                    ("max bpc", if opts.hdr { 10 } else { 8 }),
                ] {
                    if opts.hdr || c.properties.contains_key(key) {
                        add(id, &c.properties, key, v)?
                    }
                }
                add(crtc, &cp, "ACTIVE", 1)?;
                add(crtc, &cp, "MODE_ID", 0)?;
                if cp.contains_key("VRR_ENABLED") {
                    add(crtc, &cp, "VRR_ENABLED", 0)?
                }
                for key in ["GAMMA_LUT", "DEGAMMA_LUT", "CTM"] {
                    if cp.contains_key(key) {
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
                    for (o, k, id, v) in &props {
                        card.scalar_property(*id)?;
                        match k.as_str() {
                            "HDR_OUTPUT_METADATA" if hdr_metadata.is_some() => {
                                println!("{o} HDR_OUTPUT_METADATA=<PQ metadata blob>")
                            }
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
                dry_input_check?;
                if opts.hdr && FORMAT == u32::from_le_bytes(*b"XR24") {
                    return Err(
                        "HDR requires a BT.2020 PQ 10-bit pixel pipeline; XR24 renderer is SDR"
                            .into(),
                    );
                }
                return Ok(Self {
                    card,
                    pipe,
                    hdr_metadata,
                    crtc,
                    plane: plane.id,
                    cursor: cursor.map(|p| p.id),
                    mode,
                    floor,
                    policy: policy.into(),
                    props,
                });
            }
        }
        Err("no matching connected output".into())
    }
}
