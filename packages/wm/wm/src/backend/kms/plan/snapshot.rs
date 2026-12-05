//! Device-free dry run using a saved EDID and primary-plane/connector properties.
use super::{Options, Result, hdr::ConnectorPlan};
use std::path::Path;
use stilra_sys::drm::{self, Property};

pub(super) fn print(dir: &Path, opts: &Options) -> Result<()> {
    let mut caps = wm_display::parse(&std::fs::read(dir.join("edid"))?)?;
    let mut formats = Vec::new();
    let mut props = drm::Properties::new();

    for row in std::fs::read_to_string(dir.join("properties"))?.lines() {
        let fields: Vec<_> = row.split_whitespace().collect();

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
            ("GAMMA_LUT", []) => "GAMMA_LUT",
            (drm::VRR_CAPABLE, []) => drm::VRR_CAPABLE,
            (drm::VRR_ENABLED, []) => drm::VRR_ENABLED,
            ("ACTIVE", []) => "ACTIVE",
            ("GAMMA_LUT_SIZE", [size]) => {
                p.values = vec![size.parse()?];
                "GAMMA_LUT_SIZE"
            }
            _ => return Err("invalid snapshot property".into()),
        };

        props.insert(key.into(), p);
    }

    let color = ConnectorPlan::new(opts.hdr, Some(&mut caps), &props, &formats, &opts.overrides);
    color.print();

    if props.contains_key(drm::VRR_CAPABLE) || props.contains_key(drm::VRR_ENABLED) {
        let name = opts.output.as_deref().unwrap_or("snapshot");
        super::vrr::Plan::new(opts, name, &props, &props).print();
    }

    super::print_dpms(props.get("ACTIVE"));
    print_gamma(&props, opts);
    color.print_restore();
    print_gamma_restore(&props);

    if opts.scanout {
        let planes = std::fs::read_to_string(dir.join("planes"))?;
        crate::backend::kms::scanout::setup::print_snapshot(&planes)?;
    }

    Ok(())
}

/// Planned CRTC gamma table, when the snapshot has the property and the tuning fits it.
fn print_gamma(props: &drm::Properties, opts: &Options) {
    let (Some(lut), Some(size)) = (props.get("GAMMA_LUT"), props.get("GAMMA_LUT_SIZE")) else {
        return;
    };

    let size = size.values.first().copied().unwrap_or(0);

    match super::gamma::plan(&opts.tuning, size as u32) {
        Some(plan) => plan.print(lut.id),
        None => println!("GAMMA_LUT unused: software stage or neutral"),
    }
}

fn print_gamma_restore(props: &drm::Properties) {
    if let Some(lut) = props.get("GAMMA_LUT") {
        println!("restore: GAMMA_LUT id={} value={}", lut.id, lut.value);
    }
}
