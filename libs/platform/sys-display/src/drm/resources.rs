use super::{CONNECTOR, Card, EDID, PLANE, Properties, array, field, invalid, word};
use std::io;

// drm/drm.h request numbers passed to `Card::rw`.
const DRM_IOCTL_MODE_GETRESOURCES_NR: usize = 0xa0;
const DRM_IOCTL_MODE_GETCRTC_NR: usize = 0xa1;
const DRM_IOCTL_MODE_GETENCODER_NR: usize = 0xa6;
const DRM_IOCTL_MODE_GETCONNECTOR_NR: usize = 0xa7;
const DRM_IOCTL_MODE_GETPLANERESOURCES_NR: usize = 0xb5;
const DRM_IOCTL_MODE_GETPLANE_NR: usize = 0xb6;

/// drm/drm_mode.h `FORMAT_BLOB_CURRENT`: the only `IN_FORMATS` blob version.
const FORMAT_BLOB_CURRENT: u32 = 1;

// Byte offsets in drm/drm_mode.h struct drm_format_modifier_blob.
const BLOB_VERSION: usize = 0;
const BLOB_FLAGS: usize = 4;
const BLOB_COUNT_FORMATS: usize = 8;
const BLOB_FORMATS_OFFSET: usize = 12;
const BLOB_COUNT_MODIFIERS: usize = 16;
const BLOB_MODIFIERS_OFFSET: usize = 20;

/// Size of one fourcc entry in the blob's format array.
const FORMAT_SIZE: usize = 4;

// Byte offsets in drm/drm_mode.h struct drm_format_modifier.
const MODIFIER_FORMATS: usize = 0;
const MODIFIER_OFFSET: usize = 8;
const MODIFIER_VALUE: usize = 16;
const MODIFIER_RECORD_SIZE: usize = 24;

/// drm/drm_mode.h, struct drm_mode_modeinfo.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct Mode {
    pub clock: u32,
    pub hdisplay: u16,
    pub hsync_start: u16,
    pub hsync_end: u16,
    pub htotal: u16,
    pub hskew: u16,
    pub vdisplay: u16,
    pub vsync_start: u16,
    pub vsync_end: u16,
    pub vtotal: u16,
    pub vscan: u16,
    pub vrefresh: u32,
    pub flags: u32,
    pub mode_type: u32,
    pub name: [u8; 32],
}

// `Card::mode_blob` sends Mode as raw bytes, which relies on it having no padding.
const _: () = assert!(size_of::<Mode>() == 68);

/// drm/drm_mode.h, struct drm_mode_card_res.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct CardRes {
    fb_id_ptr: u64,
    crtc_id_ptr: u64,
    connector_id_ptr: u64,
    encoder_id_ptr: u64,
    count_fbs: u32,
    count_crtcs: u32,
    count_connectors: u32,
    count_encoders: u32,
    min_width: u32,
    max_width: u32,
    min_height: u32,
    max_height: u32,
}

/// drm/drm_mode.h, struct drm_mode_crtc.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct Crtc {
    pub set_connectors_ptr: u64,
    pub count_connectors: u32,
    pub crtc_id: u32,
    pub fb_id: u32,
    pub x: u32,
    pub y: u32,
    pub gamma_size: u32,
    pub mode_valid: u32,
    pub mode: Mode,
}

/// drm/drm_mode.h, struct drm_mode_get_encoder.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct Encoder {
    pub encoder_id: u32,
    pub encoder_type: u32,
    pub crtc_id: u32,
    pub possible_crtcs: u32,
    pub possible_clones: u32,
}

/// drm/drm_mode.h, struct drm_mode_get_connector.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct ConnectorInfo {
    encoders_ptr: u64,
    modes_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    count_modes: u32,
    count_props: u32,
    count_encoders: u32,
    encoder_id: u32,
    connector_id: u32,
    connector_type: u32,
    connector_type_id: u32,
    connection: u32,
    mm_width: u32,
    mm_height: u32,
    subpixel: u32,
    pad: u32,
}

/// drm/drm_mode.h, struct drm_mode_get_plane_res.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct PlaneRes {
    plane_id_ptr: u64,
    count_planes: u32,
}

/// drm/drm_mode.h, struct drm_mode_get_plane.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct PlaneInfo {
    plane_id: u32,
    crtc_id: u32,
    fb_id: u32,
    possible_crtcs: u32,
    gamma_size: u32,
    count_format_types: u32,
    format_type_ptr: u64,
}

/// Object ids and framebuffer size limits from DRM_IOCTL_MODE_GETRESOURCES.
pub struct Resources {
    pub framebuffers: Vec<u32>,
    pub crtcs: Vec<u32>,
    pub connectors: Vec<u32>,
    pub encoders: Vec<u32>,
    /// Minimum and maximum framebuffer width.
    pub width: (u32, u32),
    /// Minimum and maximum framebuffer height.
    pub height: (u32, u32),
}

/// A connector with its cached modes, properties and EDID.
pub struct Connector {
    pub id: u32,
    /// drm/drm_mode.h `DRM_MODE_CONNECTOR_*` type.
    pub kind: u32,
    /// Index among connectors of the same type, as in `HDMI-A-1`.
    pub index: u32,
    /// drm/drm_mode.h `enum drm_connector_status`: 1 connected, 2 disconnected.
    pub connection: u32,
    /// Currently bound encoder, or 0.
    pub encoder: u32,
    pub encoders: Vec<u32>,
    pub modes: Vec<Mode>,
    pub properties: Properties,
    pub edid: Option<Vec<u8>>,
}

/// A plane with its supported formats and properties.
pub struct Plane {
    pub id: u32,
    pub crtc: u32,
    pub framebuffer: u32,
    /// Bit mask over the CRTC indices of `Resources::crtcs`.
    pub possible_crtcs: u32,
    /// Fourcc codes usable without an explicit modifier.
    pub formats: Vec<u32>,
    /// Fourcc and modifier pairs from the `IN_FORMATS` blob.
    pub modifiers: Vec<(u32, u64)>,
    pub properties: Properties,
}

impl Card {
    pub fn resources(&self) -> io::Result<Resources> {
        let mut query = CardRes::default();
        let (mut framebuffers, mut crtcs, mut connectors, mut encoders) =
            (vec![], vec![], vec![], vec![]);
        snapshot!(self, DRM_IOCTL_MODE_GETRESOURCES_NR, query;
            count_fbs => fb_id_ptr: framebuffers,
            count_crtcs => crtc_id_ptr: crtcs,
            count_connectors => connector_id_ptr: connectors,
            count_encoders => encoder_id_ptr: encoders
        );

        Ok(Resources {
            framebuffers,
            crtcs,
            connectors,
            encoders,
            width: (query.min_width, query.max_width),
            height: (query.min_height, query.max_height),
        })
    }

    pub fn encoder(&self, id: u32) -> io::Result<Encoder> {
        let mut encoder = Encoder {
            encoder_id: id,
            ..Default::default()
        };

        self.rw(DRM_IOCTL_MODE_GETENCODER_NR, &mut encoder)?;

        Ok(encoder)
    }

    pub fn crtc(&self, id: u32) -> io::Result<Crtc> {
        let mut crtc = Crtc {
            crtc_id: id,
            ..Default::default()
        };

        self.rw(DRM_IOCTL_MODE_GETCRTC_NR, &mut crtc)?;

        Ok(crtc)
    }

    /// The connector with the modes and the EDID of its last probe; never blocks on it.
    pub fn connector(&self, id: u32) -> io::Result<Connector> {
        let mut query = ConnectorInfo {
            connector_id: id,
            ..Default::default()
        };

        let mut modes = vec![Mode::default()];
        let mut encoders = Vec::<u32>::new();

        // Like `snapshot!`, but a zero mode count requests a hardware reprobe, so always
        // provide room for one cached mode. Properties are queried separately below.
        loop {
            query.count_modes = modes.len() as u32;
            query.modes_ptr = modes.as_mut_ptr() as u64;
            query.count_encoders = encoders.len() as u32;
            query.encoders_ptr = encoders.as_mut_ptr() as u64;
            query.count_props = 0;

            self.rw(DRM_IOCTL_MODE_GETCONNECTOR_NR, &mut query)?;

            let modes_fit = query.count_modes as usize <= modes.len();
            let encoders_fit = query.count_encoders as usize <= encoders.len();

            if modes_fit && encoders_fit {
                modes.truncate(query.count_modes as usize);
                encoders.truncate(query.count_encoders as usize);
                break;
            }

            modes = array(query.count_modes.max(1))?;
            encoders = array(query.count_encoders)?;
        }

        let properties = self.properties(id, CONNECTOR)?;
        let edid = self.property_blob(&properties, EDID)?;

        Ok(Connector {
            id,
            kind: query.connector_type,
            index: query.connector_type_id,
            connection: query.connection,
            encoder: query.encoder_id,
            encoders,
            modes,
            properties,
            edid,
        })
    }

    /// Asks the monitor for its modes and EDID, which [`Self::connector`] then returns. The
    /// kernel does this by itself only while no session holds the display. It takes as long
    /// as the monitor needs to answer, so it does not belong on an event loop.
    pub fn probe_connector(&self, id: u32) -> io::Result<()> {
        // Room for zero modes is the request to probe.
        let mut query = ConnectorInfo {
            connector_id: id,
            ..Default::default()
        };

        self.rw(DRM_IOCTL_MODE_GETCONNECTOR_NR, &mut query)
    }

    pub fn plane_ids(&self) -> io::Result<Vec<u32>> {
        let mut query = PlaneRes::default();
        let mut ids = vec![];
        snapshot!(self, DRM_IOCTL_MODE_GETPLANERESOURCES_NR, query;
            count_planes => plane_id_ptr: ids
        );

        Ok(ids)
    }

    pub fn plane(&self, id: u32) -> io::Result<Plane> {
        let mut query = PlaneInfo {
            plane_id: id,
            ..Default::default()
        };

        let mut formats = vec![];
        snapshot!(self, DRM_IOCTL_MODE_GETPLANE_NR, query;
            count_format_types => format_type_ptr: formats
        );

        let properties = self.properties(id, PLANE)?;
        let modifiers = self
            .property_blob(&properties, "IN_FORMATS")?
            .as_deref()
            .map(parse_modifiers)
            .transpose()?
            .unwrap_or_default();

        Ok(Plane {
            id,
            crtc: query.crtc_id,
            framebuffer: query.fb_id,
            possible_crtcs: query.possible_crtcs,
            formats,
            properties,
            modifiers,
        })
    }
}

/// Expand an `IN_FORMATS` blob into (fourcc, modifier) pairs.
///
/// Each drm_format_modifier record carries a 64-bit mask over a window of the blob's
/// format array starting at its `offset`. Blob offsets need not be Rust-aligned, so
/// fields are copied out byte-wise.
fn parse_modifiers(blob: &[u8]) -> io::Result<Vec<(u32, u64)>> {
    if word(blob, BLOB_VERSION)? != FORMAT_BLOB_CURRENT || word(blob, BLOB_FLAGS)? != 0 {
        return Err(invalid());
    }

    let format_count = word(blob, BLOB_COUNT_FORMATS)? as usize;
    let formats_start = word(blob, BLOB_FORMATS_OFFSET)? as usize;
    let modifier_count = word(blob, BLOB_COUNT_MODIFIERS)? as usize;
    let modifiers_start = word(blob, BLOB_MODIFIERS_OFFSET)? as usize;

    let formats_end = formats_start + FORMAT_SIZE * format_count;
    let formats = blob.get(formats_start..formats_end).ok_or_else(invalid)?;
    let modifiers_end = modifiers_start + MODIFIER_RECORD_SIZE * modifier_count;
    let records = blob
        .get(modifiers_start..modifiers_end)
        .ok_or_else(invalid)?;

    let mut pairs = Vec::new();

    for record in records.as_chunks::<MODIFIER_RECORD_SIZE>().0 {
        let mut format_mask = u64::from_ne_bytes(field(record, MODIFIER_FORMATS)?);
        let first_format = word(record, MODIFIER_OFFSET)? as usize;
        let modifier = u64::from_ne_bytes(field(record, MODIFIER_VALUE)?);

        // Visit set bits from lowest to highest, clearing each after use.
        while format_mask != 0 {
            let i = first_format + format_mask.trailing_zeros() as usize;
            pairs.push((word(formats, FORMAT_SIZE * i)?, modifier));
            format_mask &= format_mask - 1;
        }
    }

    Ok(pairs)
}
