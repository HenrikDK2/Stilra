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
            _ => return Err("invalid snapshot property".into()),
        };

        props.insert(key.into(), p);
    }

    let color = ConnectorPlan::new(opts.hdr, Some(&mut caps), &props, &formats, &opts.overrides);
    color.print();
    color.print_restore();

    if opts.scanout {
        let planes = std::fs::read_to_string(dir.join("planes"))?;
        crate::backend::kms::scanout::setup::print_snapshot(&planes)?;
    }

    Ok(())
}
