//! Prints every capability decoded from an EDID file, e.g. `/sys/class/drm/*/edid`.
use std::{env, fmt::Debug, fs, process::ExitCode};
use stilra_display::{Capabilities, Eotf, Field, Mastering, hdr_output_metadata, parse};

/// EOTF names by CTA-861.3 EOTF code.
const EOTF_NAMES: [&str; 4] = ["SDR gamma", "HDR gamma", "PQ", "HLG"];

/// EOTFs tried for the sample HDR metadata blob, most capable first.
const METADATA_EOTFS: [Eotf; 4] = [Eotf::Pq, Eotf::Hlg, Eotf::HdrGamma, Eotf::Sdr];

fn field<T: Debug>(label: &str, value: &Option<Field<T>>) {
    if let Some(field) = value {
        println!("{label} {:?} [{:?}]", field.value, field.source)
    }
}

fn dump() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args_os().nth(1).ok_or("usage: edid-dump EDID-FILE")?;
    let capabilities = parse(&fs::read(path)?)?;

    print_identity(&capabilities);
    print_color(&capabilities);
    print_modes(&capabilities);

    for unsupported in &capabilities.unsupported {
        println!(
            "Unhandled {:?} tag {:#04x}",
            unsupported.source, unsupported.value
        )
    }

    print_hdr_metadata(&capabilities);

    Ok(())
}

fn print_identity(capabilities: &Capabilities) {
    field("Manufacturer", &capabilities.manufacturer);
    field("Product", &capabilities.product);
    field("Serial", &capabilities.serial);
    field("Display serial", &capabilities.serial_text);
    field("Name", &capabilities.name);
    field("Size mm", &capabilities.size_mm);
    field("RGBW xy", &capabilities.primaries);
    field("Max bpc", &capabilities.max_bpc);
    field("Range limits", &capabilities.limits);
    field("VRR", &capabilities.vrr);
    field("ALLM", &capabilities.allm);
    field("Video capability", &capabilities.video_capability);
}

fn print_color(capabilities: &Capabilities) {
    if let Some(colorimetry) = &capabilities.colorimetry {
        let names = colorimetry.value.names().collect::<Vec<_>>();
        println!(
            "Colorimetry {} [{:?}]",
            names.join(", "),
            colorimetry.source
        )
    }

    if let Some(eotfs) = &capabilities.hdr.eotfs {
        let names = EOTF_NAMES
            .into_iter()
            .enumerate()
            .filter_map(|(code, name)| capabilities.hdr.supports(code as u8).then_some(name))
            .collect::<Vec<_>>();
        println!("EOTFs {} [{:?}]", names.join(", "), eotfs.source)
    }

    field(
        "Static descriptor bits",
        &capabilities.hdr.static_descriptors,
    );
    field("Peak nits", &capabilities.peak_nits());
    field("Frame-average nits", &capabilities.hdr.frame_average_nits);
    let (white, source) = capabilities.reference_white();
    println!("Auto reference white {white:.0} nits [{}]", source.as_str());
    field("Minimum nits", &capabilities.min_nits());
    field("Panel luminance", &capabilities.displayid_luminance);
    field("Dynamic timing", &capabilities.dynamic_range);
}

fn print_modes(capabilities: &Capabilities) {
    let vics = capabilities
        .vics
        .iter()
        .map(|vic| vic.value)
        .collect::<Vec<_>>();
    println!("CTA VICs {vics:?}");

    for mode in &capabilities.modes {
        let timing = mode.timing;
        println!(
            "{}x{}{} {:.6} Hz, {} kHz, blank {}x{} {:?} preferred {:?}",
            timing.width,
            timing.height,
            if timing.interlaced { "i" } else { "" },
            timing.refresh_hz(),
            timing.clock_khz,
            timing.hblank,
            timing.vblank,
            mode.sources,
            mode.preferred_by
        )
    }
}

/// Prints the DRM metadata blob for the most capable supported EOTF.
fn print_hdr_metadata(capabilities: &Capabilities) {
    let Some(eotf) = METADATA_EOTFS
        .into_iter()
        .find(|eotf| capabilities.hdr.supports(*eotf as u8))
    else {
        return;
    };

    match hdr_output_metadata(capabilities, eotf, &Mastering::default()) {
        Ok(blob) => println!(
            "HDR_OUTPUT_METADATA ({eotf:?}) {}",
            blob.map(|byte| format!("{byte:02x}")).join(" ")
        ),
        Err(reason) => println!("HDR_OUTPUT_METADATA unavailable ({reason})"),
    }
}

fn main() -> ExitCode {
    match dump() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("edid-dump: {error}");
            ExitCode::FAILURE
        }
    }
}
