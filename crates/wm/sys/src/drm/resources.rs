use super::{CONNECTOR, Card, EDID, PLANE, Properties, array, field, invalid, word};
use std::io;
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

pub struct Resources {
    pub framebuffers: Vec<u32>,
    pub crtcs: Vec<u32>,
    pub connectors: Vec<u32>,
    pub encoders: Vec<u32>,
    pub width: (u32, u32),
    pub height: (u32, u32),
}

pub struct Connector {
    pub id: u32,
    pub kind: u32,
    pub index: u32,
    pub connection: u32,
    pub encoder: u32,
    pub encoders: Vec<u32>,
    pub modes: Vec<Mode>,
    pub properties: Properties,
    pub edid: Option<Vec<u8>>,
}

pub struct Plane {
    pub id: u32,
    pub crtc: u32,
    pub framebuffer: u32,
    pub possible_crtcs: u32,
    pub formats: Vec<u32>,
    pub modifiers: Vec<(u32, u64)>,
    pub properties: Properties,
}

impl Card {
    pub fn resources(&self) -> io::Result<Resources> {
        let mut q = CardRes::default();
        let (mut framebuffers, mut crtcs, mut connectors, mut encoders) =
            (vec![], vec![], vec![], vec![]);
        snapshot!(self, 0xa0, q;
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
            width: (q.min_width, q.max_width),
            height: (q.min_height, q.max_height),
        })
    }

    pub fn encoder(&self, id: u32) -> io::Result<Encoder> {
        let mut q = Encoder {
            encoder_id: id,
            ..Default::default()
        };
        self.rw(0xa6, &mut q)?;
        Ok(q)
    }

    pub fn crtc(&self, id: u32) -> io::Result<Crtc> {
        let mut q = Crtc {
            crtc_id: id,
            ..Default::default()
        };
        self.rw(0xa1, &mut q)?;
        Ok(q)
    }

    pub fn connector(&self, id: u32) -> io::Result<Connector> {
        let mut q = ConnectorInfo {
            connector_id: id,
            ..Default::default()
        };
        let mut modes = vec![Mode::default()];
        let mut encoders = Vec::<u32>::new();
        loop {
            // A zero count requests a hardware reprobe. Always provide room for one cached mode.
            q.count_modes = modes.len() as u32;
            q.modes_ptr = modes.as_mut_ptr() as u64;
            q.count_encoders = encoders.len() as u32;
            q.encoders_ptr = encoders.as_mut_ptr() as u64;
            q.count_props = 0;
            self.rw(0xa7, &mut q)?;
            if q.count_modes as usize <= modes.len() && q.count_encoders as usize <= encoders.len()
            {
                modes.truncate(q.count_modes as usize);
                encoders.truncate(q.count_encoders as usize);
                break;
            }
            modes = array(q.count_modes.max(1))?;
            encoders = array(q.count_encoders)?;
        }
        let properties = self.properties(id, CONNECTOR)?;
        let edid = self.property_blob(&properties, EDID)?;
        Ok(Connector {
            id,
            kind: q.connector_type,
            index: q.connector_type_id,
            connection: q.connection,
            encoder: q.encoder_id,
            encoders,
            modes,
            properties,
            edid,
        })
    }

    pub fn plane_ids(&self) -> io::Result<Vec<u32>> {
        let mut q = PlaneRes::default();
        let mut ids = vec![];
        snapshot!(self, 0xb5, q;
            count_planes => plane_id_ptr: ids
        );
        Ok(ids)
    }

    pub fn plane(&self, id: u32) -> io::Result<Plane> {
        let mut q = PlaneInfo {
            plane_id: id,
            ..Default::default()
        };
        let mut formats = vec![];
        snapshot!(self, 0xb6, q;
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
            crtc: q.crtc_id,
            framebuffer: q.fb_id,
            possible_crtcs: q.possible_crtcs,
            formats,
            properties,
            modifiers,
        })
    }
}
// drm/drm_mode.h, drm_format_modifier_blob and drm_format_modifier; offsets need not be Rust-aligned.
fn parse_modifiers(b: &[u8]) -> io::Result<Vec<(u32, u64)>> {
    if word(b, 0)? != 1 || word(b, 4)? != 0 {
        return Err(invalid());
    }
    let nf = word(b, 8)? as usize;
    let fo = word(b, 12)? as usize;
    let nm = word(b, 16)? as usize;
    let mo = word(b, 20)? as usize;
    let formats = b.get(fo..fo + 4 * nf).ok_or_else(invalid)?;
    let records = b.get(mo..mo + 24 * nm).ok_or_else(invalid)?;
    let mut out = Vec::new();
    for r in records.as_chunks::<24>().0 {
        let mut bits = u64::from_ne_bytes(field(r, 0)?);
        let start = word(r, 8)? as usize;
        let modifier = u64::from_ne_bytes(field(r, 16)?);
        while bits != 0 {
            let i = start + bits.trailing_zeros() as usize;
            out.push((word(formats, 4 * i)?, modifier));
            bits &= bits - 1;
        }
    }
    Ok(out)
}
