//! Device-free dry run using a saved EDID and primary-plane/connector properties.
use super::{Options, Result, hdr::ConnectorPlan};
use std::path::Path;
use stilra_sys::drm::{self, Property};

type Loaded = (stilra_display::Capabilities, drm::Properties, Vec<u32>);

/// Reads the saved EDID, connector properties and primary-plane formats.
pub(super) fn load(dir: &Path) -> Result<Loaded> {
    let caps = stilra_display::parse(&std::fs::read(dir.join("edid"))?)?;
    let mut formats = Vec::new();
    let mut props = drm::Properties::new();

    for row in std::fs::read_to_string(dir.join("properties"))?.lines() {
        // The kernel names the property `max bpc`; hand-written snapshots say `max_bpc`.
        let row = match row.trim_start().strip_prefix("max bpc") {
            Some(rest) => format!("max_bpc{rest}"),
            None => row.to_owned(),
        };

        let fields: Vec<_> = row.split_whitespace().collect();

        if fields.is_empty() {
            continue;
        }

        if let ["formats", names @ ..] = fields.as_slice() {
            for name in names {
                formats.push(u32::from_le_bytes(name.as_bytes().try_into()?));
            }

            continue;
        }

        let [key, id, previous, args @ ..] = fields.as_slice() else {
            return Err("invalid snapshot property".into());
        };

        let mut p = Property {
            id: id.parse()?,
            value: previous.parse()?,
            flags: 0,
            values: vec![],
            enums: vec![],
        };

        let key = match (*key, args) {
            (drm::HDR_OUTPUT_METADATA, []) => drm::HDR_OUTPUT_METADATA,
            (drm::COLORSPACE, ["BT2020_RGB", value]) => {
                p.enums.push((value.parse()?, "BT2020_RGB".into()));
                drm::COLORSPACE
            }
            ("max_bpc", [min, max]) => {
                p.values = vec![min.parse()?, max.parse()?];
                drm::MAX_BPC
            }
            (drm::VRR_CAPABLE, []) => drm::VRR_CAPABLE,
            (drm::VRR_ENABLED, []) => drm::VRR_ENABLED,
            ("ACTIVE", []) => "ACTIVE",
            ("rotation", capabilities) => {
                for entry in capabilities {
                    let (name, index) =
                        entry.split_once('=').ok_or("invalid rotation capability")?;
                    p.enums.push((index.parse()?, name.into()));
                }

                "rotation"
            }
            (key @ ("GAMMA_LUT" | "DEGAMMA_LUT" | "CTM"), []) => {
                p.flags = drm::DRM_MODE_PROP_BLOB;
                key
            }
            (key @ ("GAMMA_LUT_SIZE" | "DEGAMMA_LUT_SIZE"), [size]) => {
                p.value = size.parse()?;
                key
            }
            _ => return Err("invalid snapshot property".into()),
        };

        props.insert(key.into(), p);
    }

    Ok((caps, props, formats))
}

pub(super) fn print(dir: &Path, opts: &Options) -> Result<()> {
    let (mut caps, props, formats) = load(dir)?;
    let name = opts.output.as_deref().unwrap_or("snapshot");
    let request = opts.hdr_request(name);
    let color = ConnectorPlan::new(
        request,
        Some(&mut caps),
        &props,
        &formats,
        &opts.overrides,
        opts.tuning.brightness,
    );
    color.print();
    super::rotation::print(
        name,
        super::rotation::configured(opts, name),
        props.get("rotation"),
    );

    if props.contains_key(drm::VRR_CAPABLE) || props.contains_key(drm::VRR_ENABLED) {
        super::vrr::Plan::new(opts, name, &props, &props).print();
    }

    super::print_dpms(props.get("ACTIVE"));
    super::matrix::print(&props, opts, color.hdr.is_some());
    color.print_restore();

    if opts.scanout {
        let planes = std::fs::read_to_string(dir.join("planes"))?;
        crate::backend::kms::scanout::setup::print_snapshot(&planes)?;
    }

    println!("{}", report_text(dir, name, &props, &color, opts));

    Ok(())
}

/// The `hdr report` text for the snapshot, same shape as on the live compositor.
pub(super) fn report_text(
    dir: &Path,
    name: &str,
    props: &drm::Properties,
    color: &ConnectorPlan,
    opts: &Options,
) -> String {
    use crate::ctl::report::{Facts, render};

    let rows = props
        .iter()
        .map(|(key, p)| format!("{key}={} (id {})", p.value, p.id))
        .collect();
    let mut facts = Facts {
        output: name.to_owned(),
        edid: std::fs::read(dir.join("edid")).ok(),
        edid_source: "snapshot",
        objects: vec![(format!("connector {name} (snapshot)"), rows)],
        hdr: Some(color.hdr.is_some()),
        fallback: color.fallback_reason().map(str::to_owned),
        ..Facts::default()
    };

    if let Some(hdr) = &color.hdr {
        facts.committed = Some(hdr.metadata.to_vec());
        facts.format = Some(String::from_utf8_lossy(&hdr.format.to_le_bytes()).into_owned());
        facts.white = Some((hdr.white, hdr.white_source.as_str().to_owned()));
        facts.gamut = Some(
            match hdr.primaries.as_ref().map(stilra_display::native_gamut) {
                Some(Ok(_)) => "native".to_owned(),
                Some(Err(reason)) => format!("srgb ({reason})"),
                None => "srgb (no edid primaries)".to_owned(),
            },
        );
        facts.metadata = Some(
            if opts.overrides.unknown_light_levels {
                "None"
            } else if opts.overrides.content_light_levels {
                "Content"
            } else {
                "Average"
            }
            .to_owned(),
        );
    }

    render(&facts)
}
