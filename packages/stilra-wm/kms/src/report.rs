//! `hdr report`: one complete HDR diagnostics text, the same on the live compositor and on
//! a `--kms-snapshot` dry run. Sections that a source cannot fill say `none`.

use std::fmt::Write;

/// Everything a report shows that is not derived from the EDID.
#[derive(Default)]
pub struct Facts {
    pub output: String,
    pub edid: Option<Vec<u8>>,
    /// Where the EDID came from: `kms connector`, `fixture.edid`, `snapshot`.
    pub edid_source: &'static str,
    /// KMS objects (`connector DP-1 id 12`, ...) with every `name=value` property.
    pub objects: Vec<(String, Vec<String>)>,
    /// The last committed `HDR_OUTPUT_METADATA` blob.
    pub committed: Option<Vec<u8>>,
    pub format: Option<String>,
    pub white: Option<(u16, String)>,
    pub gamut: Option<String>,
    pub metadata: Option<String>,
    /// `Some(true)` HDR signalling, `Some(false)` SDR, `None` unknown.
    pub hdr: Option<bool>,
    pub fallback: Option<String>,
    /// Monitor identity (EDID manufacturer-product-serial, connector tie-break).
    pub monitor: Option<String>,
    /// Per-monitor state file and its parsed content.
    pub state_file: Option<String>,
    pub state: Option<String>,
    /// Every white candidate, strongest first: `config=- state=250 edid=400 default=300`.
    pub white_chain: Option<String>,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Raw bytes of the CTA-861.3 HDR static metadata block: extended tag 6 and its payload.
fn hdr_block(edid: &[u8]) -> Option<&[u8]> {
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

fn xy([x, y]: [f64; 2]) -> String {
    format!("({x:.4},{y:.4})")
}

fn monitor(text: &mut String, caps: &stilra_display::Capabilities) {
    let value = |text: Option<String>| text.unwrap_or_else(|| "-".into());

    let _ = writeln!(
        text,
        "pnp-id: {}",
        value(caps.manufacturer.as_ref().map(|f| f.value.clone()))
    );
    let _ = writeln!(
        text,
        "product-code: {}",
        value(
            caps.product
                .as_ref()
                .map(|f| format!("0x{0:04x} ({0})", f.value))
        )
    );
    let _ = writeln!(
        text,
        "serial: {}",
        value(caps.serial.as_ref().map(|f| f.value.to_string()))
    );
    let _ = writeln!(
        text,
        "serial-text: {}",
        value(caps.serial_text.as_ref().map(|f| f.value.clone()))
    );
    let _ = writeln!(
        text,
        "name: {}",
        value(caps.name.as_ref().map(|f| f.value.clone()))
    );
}

fn cta(text: &mut String, edid: &[u8], caps: &stilra_display::Capabilities) {
    match hdr_block(edid) {
        Some(block) => {
            let _ = writeln!(text, "hdr-block-raw: {}", hex(block));
            let byte = |at: usize| block.get(at).map_or("-".to_owned(), |b| b.to_string());
            let _ = writeln!(
                text,
                "eotf-bits: 0x{}",
                block.get(1).map_or("-".into(), |b| format!("{b:02x}"))
            );
            let _ = writeln!(
                text,
                "static-descriptor-bits: 0x{}",
                block.get(2).map_or("-".into(), |b| format!("{b:02x}"))
            );
            let nits = |field: &Option<stilra_display::Field<f64>>| {
                field
                    .as_ref()
                    .map_or("-".to_owned(), |f| format!("{:.2}", f.value))
            };

            let _ = writeln!(
                text,
                "max-luminance-raw: {} ({} nits)",
                byte(3),
                nits(&caps.hdr.peak_nits)
            );
            let _ = writeln!(
                text,
                "frame-average-raw: {} ({} nits)",
                byte(4),
                nits(&caps.hdr.frame_average_nits)
            );
            let _ = writeln!(
                text,
                "min-luminance-raw: {} ({} nits)",
                byte(5),
                nits(&caps.hdr.min_nits)
            );
        }
        None => text.push_str("hdr-block-raw: none\n"),
    }

    match &caps.colorimetry {
        Some(field) => {
            let names: Vec<_> = field.value.names().collect();
            let _ = writeln!(
                text,
                "colorimetry-bits: 0x{:04x} [{}]",
                field.value.0,
                names.join(" ")
            );
        }
        None => text.push_str("colorimetry-bits: none\n"),
    }

    match caps.displayid_luminance.as_ref().map(|field| &field.value) {
        Some(lum) => {
            let _ = writeln!(
                text,
                "displayid-luminance: full={:?} peak={:?} min={:?} nits",
                lum.full_nits, lum.peak_nits, lum.min_nits
            );
        }
        None => text.push_str("displayid-luminance: none\n"),
    }
}

fn infoframe(text: &mut String, blob: &[u8]) {
    let _ = writeln!(text, "infoframe-bytes: {}", hex(blob));

    if blob.len() < 30 {
        text.push_str("infoframe: short blob\n");
        return;
    }

    let word = |at: usize| f64::from(u16::from_le_bytes([blob[at], blob[at + 1]]));
    let point = |at: usize| [word(at) / 50_000., word(at + 2) / 50_000.];
    let _ = writeln!(
        text,
        concat!(
            "infoframe: eotf={} type={} R{} G{} B{} W{} ",
            "max-mastering={} min-mastering={} MaxCLL={} MaxFALL={}"
        ),
        blob[4],
        blob[5],
        xy(point(6)),
        xy(point(10)),
        xy(point(14)),
        xy(point(18)),
        word(22),
        word(24) / 10_000.,
        word(26),
        word(28),
    );
}

pub fn render(facts: &Facts) -> String {
    let mut text = format!("== hdr report\noutput: {}\n", facts.output);
    let caps = facts
        .edid
        .as_deref()
        .and_then(|bytes| stilra_display::parse(bytes).ok());
    text.push_str("== monitor\n");

    match &caps {
        Some(caps) => monitor(&mut text, caps),
        None => text.push_str("monitor: none (no parsable EDID)\n"),
    }

    let _ = writeln!(text, "== edid\nedid-source: {}", facts.edid_source);

    match &facts.edid {
        Some(bytes) => {
            let _ = writeln!(
                text,
                "edid-bytes: {}\nedid-hex: {}",
                bytes.len(),
                hex(bytes)
            );
        }
        None => text.push_str("edid-hex: none\n"),
    }

    text.push_str("== cta hdr and colorimetry\n");

    match (&caps, &facts.edid) {
        (Some(caps), Some(edid)) => cta(&mut text, edid, caps),
        _ => text.push_str("hdr-block-raw: none\n"),
    }

    text.push_str("== primaries\n");

    match caps.as_ref().and_then(|caps| caps.primaries.as_ref()) {
        Some(field) => {
            let [red, green, blue, white] = field.value;
            let _ = writeln!(
                text,
                "edid-primaries: R{} G{} B{} W{}",
                xy(red),
                xy(green),
                xy(blue),
                xy(white)
            );

            let _ = match stilra_display::native_gamut(&field.value) {
                Ok(_) => writeln!(text, "gamut-validation: ok"),
                Err(reason) => writeln!(text, "gamut-validation: rejected ({reason})"),
            };
        }
        None => text.push_str("edid-primaries: none\ngamut-validation: none\n"),
    }

    text.push_str("== kms properties\n");

    if facts.objects.is_empty() {
        text.push_str("kms: none (no KMS connector)\n");
    }

    for (title, rows) in &facts.objects {
        let _ = writeln!(text, "[{title}]");

        for row in rows {
            let _ = writeln!(text, "{row}");
        }
    }

    text.push_str("== signalling\n");

    match &facts.committed {
        Some(blob) => infoframe(&mut text, blob),
        None => text.push_str("infoframe-bytes: none (no HDR metadata committed)\n"),
    }

    let show = |value: &Option<String>| value.clone().unwrap_or_else(|| "-".into());
    let _ = writeln!(text, "framebuffer-format: {}", show(&facts.format));
    let _ = writeln!(
        text,
        "white: {}",
        facts
            .white
            .as_ref()
            .map_or("-".into(), |(nits, source)| format!(
                "{nits} nits (source {source})"
            ))
    );
    let _ = writeln!(text, "gamut: {}", show(&facts.gamut));
    let _ = writeln!(text, "metadata-mode: {}", show(&facts.metadata));

    let decision = match facts.hdr {
        Some(true) => "HDR",
        Some(false) => "SDR",
        None => "unknown",
    };

    let _ = writeln!(text, "decision: {decision}");
    let _ = writeln!(text, "fallback-reason: {}", show(&facts.fallback));
    let _ = writeln!(text, "monitor-id: {}", show(&facts.monitor));
    let _ = writeln!(text, "state-file: {}", show(&facts.state_file));
    let _ = writeln!(text, "state: {}", show(&facts.state));
    let _ = writeln!(text, "white-chain: {}", show(&facts.white_chain));

    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_lowercase_and_zero_padded() {
        assert_eq!(hex(&[0, 0x0a, 0xff]), "000aff");
        assert_eq!(hex(&[]), "");
    }

    #[test]
    fn hdr_block_bytes_are_found_in_a_cta_extension() {
        let mut edid = vec![0; 256];
        edid[128] = 0x02;
        edid[130] = 4 + 7;
        edid[132..139].copy_from_slice(&[0xE6, 6, 5, 1, 97, 96, 0]);

        assert_eq!(hdr_block(&edid), Some(&[6, 5, 1, 97, 96, 0][..]));
        assert_eq!(hdr_block(&edid[..128]), None);
    }

    #[test]
    fn empty_facts_keep_every_section() {
        let text = render(&Facts::default());

        for key in [
            "monitor:",
            "edid-hex: none",
            "hdr-block-raw: none",
            "kms: none",
            "decision: unknown",
            "monitor-id: -",
            "state-file: -",
            "white-chain: -",
        ] {
            assert!(text.contains(key), "{key}\n{text}");
        }
    }
}
