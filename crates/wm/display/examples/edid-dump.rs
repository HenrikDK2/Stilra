use std::{env, fmt::Debug, fs, process::ExitCode};
use wm_display::{Eotf, Field, Mastering, hdr_output_metadata, parse};
fn field<T: Debug>(label: &str, value: &Option<Field<T>>) {
    if let Some(v) = value {
        println!("{label} {:?} [{:?}]", v.value, v.source)
    }
}

fn dump() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args_os().nth(1).ok_or("usage: edid-dump EDID-FILE")?;
    let c = parse(&fs::read(path)?)?;
    field("Manufacturer", &c.manufacturer);
    field("Product", &c.product);
    field("Serial", &c.serial);
    field("Display serial", &c.serial_text);
    field("Name", &c.name);
    field("Size mm", &c.size_mm);
    field("RGBW xy", &c.primaries);
    field("Max bpc", &c.max_bpc);
    field("Range limits", &c.limits);
    field("VRR", &c.vrr);
    field("ALLM", &c.allm);
    field("Video capability", &c.video_capability);
    if let Some(color) = &c.colorimetry {
        println!(
            "Colorimetry {} [{:?}]",
            color.value.names().collect::<Vec<_>>().join(", "),
            color.source
        )
    }
    if let Some(e) = &c.hdr.eotfs {
        let names = ["SDR gamma", "HDR gamma", "PQ", "HLG"];
        println!(
            "EOTFs {} [{:?}]",
            names
                .into_iter()
                .enumerate()
                .filter_map(|(i, n)| c.hdr.supports(i as u8).then_some(n))
                .collect::<Vec<_>>()
                .join(", "),
            e.source
        )
    }
    field("Static descriptor bits", &c.hdr.static_descriptors);
    field("Peak nits", &c.peak_nits());
    field("Frame-average nits", &c.hdr.frame_average_nits);
    field("Minimum nits", &c.min_nits());
    field("Panel luminance", &c.displayid_luminance);
    field("Dynamic timing", &c.dynamic_range);
    println!(
        "CTA VICs {:?}",
        c.vics.iter().map(|v| v.value).collect::<Vec<_>>()
    );
    for m in &c.modes {
        let t = m.timing;
        println!(
            "{}x{}{} {:.6} Hz, {} kHz, blank {}x{} {:?} preferred {:?}",
            t.width,
            t.height,
            if t.interlaced { "i" } else { "" },
            t.refresh_hz(),
            t.clock_khz,
            t.hblank,
            t.vblank,
            m.sources,
            m.preferred_by
        )
    }
    for v in &c.unsupported {
        println!("Unhandled {:?} tag {:#04x}", v.source, v.value)
    }
    let eotf = [Eotf::Pq, Eotf::Hlg, Eotf::HdrGamma, Eotf::Sdr]
        .into_iter()
        .find(|e| c.hdr.supports(*e as u8));
    if let Some(e) = eotf {
        match hdr_output_metadata(&c, e, &Mastering::default()) {
            Ok(blob) => println!(
                "HDR_OUTPUT_METADATA ({e:?}) {}",
                blob.map(|v| format!("{v:02x}")).join(" ")
            ),
            Err(reason) => println!("HDR_OUTPUT_METADATA unavailable ({reason})"),
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match dump() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("edid-dump: {e}");
            ExitCode::FAILURE
        }
    }
}
