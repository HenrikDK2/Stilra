//! The EDID sections of the report: monitor identity, HDR static metadata and colorimetry.

use std::fmt::Write;

use super::hex;

/// Raw bytes of the CTA-861.3 HDR static metadata block: extended tag 6 and its payload.
pub(super) fn hdr_block(edid: &[u8]) -> Option<&[u8]> {
    for block in edid.as_chunks::<128>().0.iter().skip(1) {
        let end = usize::from(block[2]).clamp(4, 127);

        if block[0] != 0x02 {
            continue;
        }

        let mut at = 4;

        while at < end {
            let (tag, len) = (block[at] >> 5, usize::from(block[at] & 31));
            let payload = block.get(at + 1..at + 1 + len)?;

            if tag == 7 && payload.first() == Some(&6) {
                return Some(payload);
            }

            at += 1 + len;
        }
    }

    None
}

pub(super) fn monitor(text: &mut String, caps: &stilra_display::Capabilities) {
    let value = |text: Option<String>| text.unwrap_or_else(|| "-".into());

    writeln!(
        text,
        "pnp-id: {}",
        value(caps.manufacturer.as_ref().map(|f| f.value.clone()))
    )
    .expect("write to string");
    writeln!(
        text,
        "product-code: {}",
        value(
            caps.product
                .as_ref()
                .map(|f| format!("0x{0:04x} ({0})", f.value))
        )
    )
    .expect("write to string");
    writeln!(
        text,
        "serial: {}",
        value(caps.serial.as_ref().map(|f| f.value.to_string()))
    )
    .expect("write to string");
    writeln!(
        text,
        "serial-text: {}",
        value(caps.serial_text.as_ref().map(|f| f.value.clone()))
    )
    .expect("write to string");
    writeln!(
        text,
        "name: {}",
        value(caps.name.as_ref().map(|f| f.value.clone()))
    )
    .expect("write to string");
}

pub(super) fn cta(text: &mut String, edid: &[u8], caps: &stilra_display::Capabilities) {
    match hdr_block(edid) {
        Some(block) => {
            writeln!(text, "hdr-block-raw: {}", hex(block)).expect("write to string");
            let byte = |at: usize| block.get(at).map_or("-".to_owned(), |b| b.to_string());
            writeln!(
                text,
                "eotf-bits: 0x{}",
                block.get(1).map_or("-".into(), |b| format!("{b:02x}"))
            )
            .expect("write to string");
            writeln!(
                text,
                "static-descriptor-bits: 0x{}",
                block.get(2).map_or("-".into(), |b| format!("{b:02x}"))
            )
            .expect("write to string");
            let nits = |field: &Option<stilra_display::Field<f64>>| {
                field
                    .as_ref()
                    .map_or("-".to_owned(), |f| format!("{:.2}", f.value))
            };

            writeln!(
                text,
                "max-luminance-raw: {} ({} nits)",
                byte(3),
                nits(&caps.hdr.peak_nits)
            )
            .expect("write to string");
            writeln!(
                text,
                "frame-average-raw: {} ({} nits)",
                byte(4),
                nits(&caps.hdr.frame_average_nits)
            )
            .expect("write to string");
            writeln!(
                text,
                "min-luminance-raw: {} ({} nits)",
                byte(5),
                nits(&caps.hdr.min_nits)
            )
            .expect("write to string");
        }
        None => text.push_str("hdr-block-raw: none\n"),
    }

    match &caps.colorimetry {
        Some(field) => {
            let names: Vec<_> = field.value.names().collect();
            writeln!(
                text,
                "colorimetry-bits: 0x{:04x} [{}]",
                field.value.0,
                names.join(" ")
            )
            .expect("write to string");
        }
        None => text.push_str("colorimetry-bits: none\n"),
    }

    match caps.displayid_luminance.as_ref().map(|field| &field.value) {
        Some(lum) => {
            writeln!(
                text,
                "displayid-luminance: full={:?} peak={:?} min={:?} nits",
                lum.full_nits, lum.peak_nits, lum.min_nits
            )
            .expect("write to string");
        }
        None => text.push_str("displayid-luminance: none\n"),
    }
}
