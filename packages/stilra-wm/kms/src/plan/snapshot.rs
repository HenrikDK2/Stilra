//! Device-free dry run using a saved EDID and primary-plane/connector properties.
use super::{Options, Result, hdr::ConnectorPlan};
use std::path::Path;
use stilra_sys_display::drm::{self, Property};

type Loaded = (stilra_display::Capabilities, drm::Properties, Vec<u32>);

/// Reads the saved EDID, connector properties and primary-plane formats.
pub fn load(dir: &Path) -> Result<Loaded> {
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

pub fn print(dir: &Path, opts: &Options) -> Result<()> {
    let (mut caps, props, formats) = load(dir)?;
    let name = opts.output.as_deref().unwrap_or("snapshot");
    let description = caps.description();
    let request = opts.hdr_request_for(name, &description);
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
        super::vrr::Plan::new(opts, name, &description, &props, &props).print();
    }

    super::print_dpms(props.get("ACTIVE"));
    super::matrix::print(&props, opts, color.hdr.is_some());
    color.print_restore();

    if opts.scanout {
        let planes = std::fs::read_to_string(dir.join("planes"))?;
        crate::scanout::setup::print_snapshot(&planes)?;
    }

    Ok(())
}
