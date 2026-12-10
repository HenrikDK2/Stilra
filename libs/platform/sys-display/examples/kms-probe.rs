//! Inspect cached KMS state and evdev capabilities without consuming input.
use std::{io, path::Path};
use stilra_sys_display::{device, drm, evdev};

/// drm/drm_mode.h `DRM_MODE_CONNECTOR_*` names, indexed by connector type.
const CONNECTOR_TYPE_NAMES: [&str; 21] = [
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

// drm/drm_mode.h `enum drm_connector_status`.
const DRM_MODE_CONNECTED: u32 = 1;
const DRM_MODE_DISCONNECTED: u32 = 2;

// drm/drm_mode.h mode flags.
const DRM_MODE_FLAG_INTERLACE: u32 = 1 << 4;
const DRM_MODE_FLAG_DBLSCAN: u32 = 1 << 5;

fn properties(props: &drm::Properties, keys: &[&str]) {
    for &key in keys {
        match props.get(key) {
            Some(property) => println!(
                "    {key}={} ({}, values {:?}, enums {:?})",
                property.value,
                property.kind(),
                property.values,
                property.enums
            ),
            None => println!("    {key} absent"),
        }
    }
}

fn connection_name(connection: u32) -> &'static str {
    match connection {
        DRM_MODE_CONNECTED => "connected",
        DRM_MODE_DISCONNECTED => "disconnected",
        _ => "unknown",
    }
}

/// Vertical refresh in Hz from the mode timings, or the reported rate without timings.
fn refresh_hz(mode: &drm::Mode) -> f64 {
    if mode.htotal == 0 || mode.vtotal == 0 {
        return f64::from(mode.vrefresh);
    }

    let interlace_factor = if mode.flags & DRM_MODE_FLAG_INTERLACE != 0 {
        2.0
    } else {
        1.0
    };

    let double_scan_factor = if mode.flags & DRM_MODE_FLAG_DBLSCAN != 0 {
        2.0
    } else {
        1.0
    };

    f64::from(mode.clock) * 1000.0 * interlace_factor
        / f64::from(mode.htotal)
        / f64::from(mode.vtotal)
        / double_scan_factor
        / f64::from(mode.vscan.max(1))
}

/// Fourcc text with a note for 10-bit and FP16 formats.
fn format_label(format: u32) -> String {
    let bytes = format.to_le_bytes();
    let fourcc = String::from_utf8_lossy(&bytes);

    match &bytes {
        b"XR30" | b"AR30" | b"XB30" | b"AB30" => format!("{fourcc}(10-bit)"),
        b"XR4H" | b"AR4H" | b"XB4H" | b"AB4H" => format!("{fourcc}(FP16)"),
        _ => fourcc.into_owned(),
    }
}

fn probe_connector(card: &drm::Card, id: u32) -> io::Result<()> {
    let connector = card.connector(id)?;
    println!(
        "  {}-{} (id {id}) {} EDID {} bytes",
        CONNECTOR_TYPE_NAMES
            .get(connector.kind as usize)
            .unwrap_or(&"Unknown"),
        connector.index,
        connection_name(connector.connection),
        connector.edid.as_ref().map_or(0, Vec::len)
    );

    for mode in &connector.modes {
        let hz = refresh_hz(mode);
        println!("    {}x{} @ {hz:.2} Hz", mode.hdisplay, mode.vdisplay);
    }

    properties(
        &connector.properties,
        &[
            drm::VRR_CAPABLE,
            drm::HDR_OUTPUT_METADATA,
            drm::COLORSPACE,
            drm::MAX_BPC,
        ],
    );

    Ok(())
}

fn probe_plane(card: &drm::Card, id: u32) -> io::Result<()> {
    let plane = card.plane(id)?;
    let formats: Vec<_> = plane
        .formats
        .iter()
        .map(|&format| format_label(format))
        .collect();
    println!(
        "  plane {id} formats {} ({} format/modifier pairs)",
        formats.join(" "),
        plane.modifiers.len()
    );
    properties(
        &plane.properties,
        &[drm::COLOR_PIPELINE, drm::COLOR_ENCODING, drm::COLOR_RANGE],
    );

    Ok(())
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

    let resources = card.resources()?;

    for id in resources.connectors {
        probe_connector(&card, id)?;
    }

    for id in resources.crtcs {
        let crtc = card.crtc(id)?;
        println!("  CRTC {id} active={}", crtc.mode_valid != 0);
        properties(&card.properties(id, drm::CRTC)?, &[drm::VRR_ENABLED]);
    }

    for id in card.plane_ids()? {
        probe_plane(&card, id)?;
    }

    Ok(())
}

fn probe_input(input: &device::Input) {
    print!("{} {}", input.node.display(), input.name);
    let probed = evdev::Device::open(&input.node)
        .and_then(|device| Ok((device.identity()?, device.capabilities()?)));

    match probed {
        Ok((identity, capabilities)) => println!(
            " {:04x}:{:04x} keyboard={} pointer={}",
            identity.vendor,
            identity.product,
            capabilities.keyboard(),
            capabilities.pointer()
        ),
        Err(error) => println!(": {error}"),
    }
}

fn main() -> io::Result<()> {
    for card in device::cards()? {
        println!(
            "{} connectors {}",
            card.node.display(),
            card.connectors.join(" ")
        );

        if let Err(error) = probe(&card.node) {
            println!("  {} probe failed: {error}", card.node.display());
        }
    }

    for input in device::inputs()? {
        probe_input(&input);
    }

    Ok(())
}
