//! Inspect cached KMS state and evdev capabilities without consuming input.
use std::{io, path::Path};
use wm_sys::{device, drm, evdev};

fn properties(props: &drm::Properties, keys: &[&str]) {
    for &key in keys {
        match props.get(key) {
            Some(p) => println!(
                "    {key}={} ({}, values {:?}, enums {:?})",
                p.value,
                p.kind(),
                p.values,
                p.enums
            ),
            None => println!("    {key} absent"),
        }
    }
}

fn probe(path: &Path) -> io::Result<()> {
    let card = drm::Card::open(path, false)?;
    // Client caps affect only this file description.
    println!("  universal planes {:?}", card.universal_planes());
    println!("  atomic {:?}", card.atomic());
    println!(
        "  plane color pipeline client cap {:?}",
        card.color_pipeline()
    );
    let res = card.resources()?;
    for id in res.connectors {
        let c = card.connector(id)?;
        let kinds = [
            "Unknown",
            "VGA",
            "DVI-I",
            "DVI-D",
            "DVI-A",
            "Composite",
            "SVIDEO",
            "LVDS",
            "Component",
            "DIN",
            "DP",
            "HDMI-A",
            "HDMI-B",
            "TV",
            "eDP",
            "Virtual",
            "DSI",
            "DPI",
            "Writeback",
            "SPI",
            "USB",
        ];
        println!(
            "  {}-{} (id {id}) {} EDID {} bytes",
            kinds.get(c.kind as usize).unwrap_or(&"Unknown"),
            c.index,
            match c.connection {
                1 => "connected",
                2 => "disconnected",
                _ => "unknown",
            },
            c.edid.as_ref().map_or(0, Vec::len)
        );
        for mode in c.modes {
            let hz = if mode.htotal == 0 || mode.vtotal == 0 {
                f64::from(mode.vrefresh)
            } else {
                f64::from(mode.clock) * 1000.0 * if mode.flags & 16 != 0 { 2.0 } else { 1.0 }
                    / f64::from(mode.htotal)
                    / f64::from(mode.vtotal)
                    / if mode.flags & 32 != 0 { 2.0 } else { 1.0 }
                    / f64::from(mode.vscan.max(1))
            };
            println!("    {}x{} @ {hz:.2} Hz", mode.hdisplay, mode.vdisplay);
        }
        properties(
            &c.properties,
            &[
                drm::VRR_CAPABLE,
                drm::HDR_OUTPUT_METADATA,
                drm::COLORSPACE,
                drm::MAX_BPC,
            ],
        );
    }
    for id in res.crtcs {
        let crtc = card.crtc(id)?;
        println!("  CRTC {id} active={}", crtc.mode_valid != 0);
        properties(&card.properties(id, drm::CRTC)?, &[drm::VRR_ENABLED]);
    }
    for id in card.plane_ids()? {
        let p = card.plane(id)?;
        let formats: Vec<_> = p
            .formats
            .iter()
            .map(|f| {
                let bytes = f.to_le_bytes();
                let fourcc = String::from_utf8_lossy(&bytes);
                match &bytes {
                    b"XR30" | b"AR30" | b"XB30" | b"AB30" => format!("{fourcc}(10-bit)"),
                    b"XR4H" | b"AR4H" | b"XB4H" | b"AB4H" => format!("{fourcc}(FP16)"),
                    _ => fourcc.into_owned(),
                }
            })
            .collect();
        println!(
            "  plane {id} formats {} ({} format/modifier pairs)",
            formats.join(" "),
            p.modifiers.len()
        );
        properties(
            &p.properties,
            &[drm::COLOR_PIPELINE, drm::COLOR_ENCODING, drm::COLOR_RANGE],
        );
    }
    Ok(())
}

fn main() -> io::Result<()> {
    for card in device::cards()? {
        println!(
            "{} connectors {}",
            card.node.display(),
            card.connectors.join(" ")
        );
        if let Err(e) = probe(&card.node) {
            println!("  {} probe failed: {e}", card.node.display());
        }
    }
    for input in device::inputs()? {
        print!("{} {}", input.node.display(), input.name);
        match evdev::Device::open(&input.node).and_then(|d| Ok((d.identity()?, d.capabilities()?)))
        {
            Ok((id, c)) => println!(
                " {:04x}:{:04x} keyboard={} pointer={}",
                id.vendor,
                id.product,
                c.keyboard(),
                c.pointer()
            ),
            Err(e) => println!(": {e}"),
        }
    }
    Ok(())
}
