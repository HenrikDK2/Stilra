//! CTA-861 extension decoding (CTA-861-H, CTA-861.3).
use super::*;

const SOURCE: Source = Source::Cta;

// CTA extension block layout.
const DETAILED_TIMINGS_OFFSET: usize = 2;
/// Byte 3 bits 3:0: number of native detailed timings.
const NATIVE_TIMING_COUNT: usize = 3;
const NATIVE_TIMING_COUNT_MASK: u8 = 15;
const DATA_BLOCKS_START: usize = 4;
const CHECKSUM_OFFSET: usize = 127;
const DETAILED_TIMING_LEN: usize = 18;

// Data block header: tag in bits 7:5, payload length in bits 4:0.
const DATA_BLOCK_TAG_SHIFT: u8 = 5;
const DATA_BLOCK_LENGTH_MASK: u8 = 31;

// Data block tags.
const VIDEO_DATA_BLOCK: u8 = 2;
const VENDOR_SPECIFIC_DATA_BLOCK: u8 = 3;
const EXTENDED_TAG_DATA_BLOCK: u8 = 7;

// Extended tags, the first payload byte of an extended tag block.
const VIDEO_CAPABILITY_BLOCK: u8 = 0x00;
const COLORIMETRY_BLOCK: u8 = 0x05;
const HDR_STATIC_METADATA_BLOCK: u8 = 0x06;
const HDMI_FORUM_SINK_CAPABILITY_BLOCK: u8 = 0x79;

// IEEE OUIs opening vendor-specific blocks, least significant byte first.
const OUI_LEN: usize = 3;
const AMD_OUI: [u8; OUI_LEN] = [0x1a, 0x00, 0x00];
const HDMI_FORUM_OUI: [u8; OUI_LEN] = [0xd8, 0x5d, 0xc4];

/// Short video descriptors 129..=192 carry VIC 1..=64 with the native flag.
const NATIVE_SVDS: std::ops::RangeInclusive<u8> = 129..=192;
const NATIVE_SVD_VIC_MASK: u8 = 127;

/// HDR static metadata data block (CTA-861.3).
#[derive(Clone, Debug, Default)]
pub struct Hdr {
    /// Bit `n` set: EOTF `n` supported (see [`Eotf`]).
    pub eotfs: Option<Field<u8>>,
    /// Bit 0 set: static metadata type 1 supported.
    pub static_descriptors: Option<Field<u8>>,
    pub peak_nits: Option<Field<f64>>,
    pub frame_average_nits: Option<Field<f64>>,
    pub min_nits: Option<Field<f64>>,
}

impl Hdr {
    /// True when the sink reports EOTF code `eotf`; codes 8 and up never match.
    pub fn supports(&self, eotf: u8) -> bool {
        eotf < 8
            && self
                .eotfs
                .as_ref()
                .is_some_and(|eotfs| eotfs.value & (1 << eotf) != 0)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum VrrKind {
    FreeSync,
    HdmiForum,
    AdaptiveSync,
    DynamicTiming,
}

#[derive(Clone, Debug)]
pub struct Vrr {
    pub min_hz: u16,
    pub max_hz: u16,
    pub kind: VrrKind,
}

impl Capabilities {
    /// Records a VRR range. A zero bound means "not reported" and is skipped.
    pub(super) fn range(
        &mut self,
        source: Source,
        kind: VrrKind,
        min: u8,
        max: u16,
    ) -> Result<(), Error> {
        if min == 0 || max == 0 {
            return Ok(());
        }

        if u16::from(min) > max {
            return Err("inverted VRR range");
        }

        self.vrr = Some(source.field(Vrr {
            min_hz: min.into(),
            max_hz: max,
            kind,
        }));

        Ok(())
    }
}

/// Colorimetry data block bits; bit `n` names entry `n`.
const COLORIMETRY_NAMES: [&str; 16] = [
    "xvYCC601",
    "xvYCC709",
    "sYCC601",
    "opYCC601",
    "opRGB",
    "BT2020cYCC",
    "BT2020YCC",
    "BT2020RGB",
    "",
    "",
    "",
    "",
    "",
    "",
    "ICtCp",
    "ST2113RGB (DCI-P3)",
];

/// Colorimetry data block bitmap: byte 3 in the low bits, byte 4 in the high bits.
#[derive(Clone, Debug)]
pub struct Colorimetry(pub u16);

impl Colorimetry {
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        COLORIMETRY_NAMES
            .into_iter()
            .enumerate()
            .filter_map(|(bit, name)| {
                (!name.is_empty() && self.0 & (1 << bit) != 0).then_some(name)
            })
    }
}

/// Video capability data block. Scan fields are 2-bit codes.
#[derive(Clone, Debug)]
pub struct VideoCapability {
    pub selectable_ycc: bool,
    pub selectable_rgb: bool,
    pub preferred_scan: u8,
    pub it_scan: u8,
    pub ce_scan: u8,
}

/// Decodes a CTA-861 extension block: data block collection, then detailed timings.
pub(super) fn parse(
    capabilities: &mut Capabilities,
    block: &[u8; EDID_BLOCK_LEN],
) -> Result<(), Error> {
    let timings_start = usize::from(block[DETAILED_TIMINGS_OFFSET]);

    if timings_start == 0 {
        return Ok(());
    }

    let data_blocks = block
        .get(DATA_BLOCKS_START..timings_start)
        .filter(|_| timings_start <= CHECKSUM_OFFSET)
        .ok_or("invalid CTA data offset")?;
    collection(capabilities, data_blocks)?;

    let native_count = usize::from(block[NATIVE_TIMING_COUNT] & NATIVE_TIMING_COUNT_MASK);
    let descriptors = block[timings_start..CHECKSUM_OFFSET]
        .as_chunks::<DETAILED_TIMING_LEN>()
        .0;
    for (index, descriptor) in descriptors.iter().enumerate() {
        // A zero pixel clock ends the detailed timings; padding follows.
        if le(descriptor, 0) == 0 {
            break;
        }

        capabilities.add_detailed_timing(descriptor, SOURCE, index < native_count)?
    }

    Ok(())
}

/// Decodes a CTA data block collection. DisplayID embeds the same format.
pub(super) fn collection(capabilities: &mut Capabilities, mut data: &[u8]) -> Result<(), Error> {
    while let Some((&header, rest)) = data.split_first() {
        let length = usize::from(header & DATA_BLOCK_LENGTH_MASK);
        let (payload, next) = rest
            .split_at_checked(length)
            .ok_or("truncated CTA data block")?;

        data_block(capabilities, header >> DATA_BLOCK_TAG_SHIFT, payload)?;
        data = next
    }

    Ok(())
}

fn data_block(capabilities: &mut Capabilities, tag: u8, payload: &[u8]) -> Result<(), Error> {
    match tag {
        VIDEO_DATA_BLOCK => video_data_block(capabilities, payload),
        VENDOR_SPECIFIC_DATA_BLOCK => vendor_specific_block(capabilities, payload)?,
        EXTENDED_TAG_DATA_BLOCK => extended_tag_block(capabilities, payload)?,
        _ => capabilities.unsupported.push(SOURCE.field(tag)),
    }

    Ok(())
}

/// Short video descriptors. Native VICs mark preferred modes.
fn video_data_block(capabilities: &mut Capabilities, descriptors: &[u8]) {
    for &descriptor in descriptors {
        let native = NATIVE_SVDS.contains(&descriptor);

        let vic = if native {
            descriptor & NATIVE_SVD_VIC_MASK
        } else {
            descriptor
        };

        capabilities.vics.push(SOURCE.field(vic));

        if let Some(timing) = timings::vic(vic) {
            capabilities.add_mode(timing, SOURCE, native)
        }
    }
}

// AMD FreeSync vendor-specific block, offsets after the OUI.
const FREESYNC_VERSION: usize = 0;
const FREESYNC_MIN_HZ: usize = 2;
const FREESYNC_MAX_HZ: usize = 3;
const FREESYNC_MIN_LEN: usize = 4;
const FREESYNC_V3_MAX_HZ: std::ops::Range<usize> = 10..12;
const FREESYNC_V3_MAX_HZ_MASK: u16 = 1023;

fn vendor_specific_block(capabilities: &mut Capabilities, payload: &[u8]) -> Result<(), Error> {
    match payload.split_first_chunk::<OUI_LEN>() {
        Some((&AMD_OUI, body)) if body.len() >= FREESYNC_MIN_LEN => freesync(capabilities, body),
        Some((&HDMI_FORUM_OUI, body)) => hdmi_forum(capabilities, body),
        _ => {
            let tag = VENDOR_SPECIFIC_DATA_BLOCK;
            capabilities.unsupported.push(SOURCE.field(tag));
            Ok(())
        }
    }
}

/// FreeSync range. Version 3 widens the maximum refresh rate to 10 bits.
fn freesync(capabilities: &mut Capabilities, body: &[u8]) -> Result<(), Error> {
    let max_hz = if body[FREESYNC_VERSION] >= 3 {
        let wide_max = body
            .get(FREESYNC_V3_MAX_HZ)
            .ok_or("short FreeSync v3 range")?;
        le(wide_max, 0) & FREESYNC_V3_MAX_HZ_MASK
    } else {
        u16::from(body[FREESYNC_MAX_HZ])
    };

    capabilities.range(SOURCE, VrrKind::FreeSync, body[FREESYNC_MIN_HZ], max_hz)
}

// HDMI Forum vendor-specific and sink capability block fields, offsets after
// the OUI or after the extended tag and its two following bytes (HDMI 2.1).
const HDMI_FORUM_FEATURE_FLAGS: usize = 4;
const HDMI_FORUM_ALLM: u8 = 0x02;
const HDMI_FORUM_VRR_MIN: usize = 5;
const HDMI_FORUM_VRR_MAX_LOW: usize = 6;
const HDMI_FORUM_VRR_MIN_MASK: u8 = 63;
const HDMI_FORUM_VRR_MAX_HIGH_MASK: u8 = 192;

/// ALLM support and the VRR range: 6-bit minimum, 10-bit maximum whose high
/// bits share the minimum's byte.
fn hdmi_forum(capabilities: &mut Capabilities, body: &[u8]) -> Result<(), Error> {
    if let Some(flags) = body.get(HDMI_FORUM_FEATURE_FLAGS) {
        capabilities.allm = Some(SOURCE.field(flags & HDMI_FORUM_ALLM != 0))
    }

    if let Some(&vrr_byte) = body.get(HDMI_FORUM_VRR_MIN) {
        let max_low = *body
            .get(HDMI_FORUM_VRR_MAX_LOW)
            .ok_or("short HDMI Forum VRR range")?;
        let min_hz = vrr_byte & HDMI_FORUM_VRR_MIN_MASK;
        let max_hz = u16::from(vrr_byte & HDMI_FORUM_VRR_MAX_HIGH_MASK) * 4 + u16::from(max_low);

        capabilities.range(SOURCE, VrrKind::HdmiForum, min_hz, max_hz)?
    }

    Ok(())
}

/// Extended tag blocks: the first payload byte selects the block type.
fn extended_tag_block(capabilities: &mut Capabilities, payload: &[u8]) -> Result<(), Error> {
    match payload {
        [HDMI_FORUM_SINK_CAPABILITY_BLOCK, _, _, body @ ..] => hdmi_forum(capabilities, body)?,
        [VIDEO_CAPABILITY_BLOCK, flags, ..] => {
            capabilities.video_capability = Some(SOURCE.field(video_capability(*flags)))
        }
        [COLORIMETRY_BLOCK, low, high, ..] => {
            let bitmap = u16::from_le_bytes([*low, *high]);
            capabilities.colorimetry = Some(SOURCE.field(Colorimetry(bitmap)))
        }
        [
            HDR_STATIC_METADATA_BLOCK,
            eotfs,
            descriptors,
            luminance @ ..,
        ] => hdr_static_metadata(&mut capabilities.hdr, *eotfs, *descriptors, luminance),
        [
            VIDEO_CAPABILITY_BLOCK | COLORIMETRY_BLOCK | HDR_STATIC_METADATA_BLOCK,
            ..,
        ]
        | [] => {
            return Err("short CTA extended block");
        }
        [extended_tag, ..] => capabilities.unsupported.push(SOURCE.field(*extended_tag)),
    }

    Ok(())
}

fn video_capability(flags: u8) -> VideoCapability {
    VideoCapability {
        selectable_ycc: flags & 0x80 != 0,
        selectable_rgb: flags & 0x40 != 0,
        preferred_scan: flags >> 4 & 3,
        it_scan: flags >> 2 & 3,
        ce_scan: flags & 3,
    }
}

/// HDR static metadata block. Luminance bytes, all optional:
/// max, max frame-average, min. Zero means "not reported".
fn hdr_static_metadata(hdr: &mut Hdr, eotfs: u8, descriptors: u8, luminance: &[u8]) {
    let code = |index: usize| luminance.get(index).copied().filter(|code| *code != 0);

    hdr.eotfs = Some(SOURCE.field(eotfs));
    hdr.static_descriptors = Some(SOURCE.field(descriptors));
    hdr.peak_nits = code(0).map(|max| SOURCE.field(max_luminance_nits(max)));
    hdr.frame_average_nits = code(1).map(|average| SOURCE.field(max_luminance_nits(average)));

    // The minimum luminance is relative to the peak, so it needs one.
    hdr.min_nits = hdr
        .peak_nits
        .as_ref()
        .zip(code(2))
        .map(|(peak, min)| SOURCE.field(min_luminance_nits(peak.value, min)));
}

/// CTA-861.3 maximum luminance code: 50 * 2^(code / 32) nits.
fn max_luminance_nits(code: u8) -> f64 {
    50. * 2f64.powf(f64::from(code) / 32.)
}

/// CTA-861.3 minimum luminance code: peak * (code / 255)^2 / 100 nits.
fn min_luminance_nits(peak_nits: f64, code: u8) -> f64 {
    peak_nits * (f64::from(code) / 255.).powi(2) / 100.
}
