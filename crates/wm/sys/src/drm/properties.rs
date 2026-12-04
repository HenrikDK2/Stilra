use super::{Card, Mode, array, invalid};
use std::{collections::BTreeMap, io};
/// drm/drm_mode.h, struct drm_mode_property_enum.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct EnumEntry {
    pub value: u64,
    pub name: [u8; 32],
}

/// drm/drm_mode.h, struct drm_mode_get_property.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct PropInfo {
    values_ptr: u64,
    enum_blob_ptr: u64,
    prop_id: u32,
    flags: u32,
    name: [u8; 32],
    count_values: u32,
    count_enum_blobs: u32,
}

/// drm/drm_mode.h, struct drm_mode_obj_get_properties.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct ObjProps {
    props_ptr: u64,
    prop_values_ptr: u64,
    count_props: u32,
    obj_id: u32,
    obj_type: u32,
}

/// drm/drm_mode.h, struct drm_mode_get_blob.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct GetBlob {
    blob_id: u32,
    length: u32,
    data: u64,
}

/// drm/drm_mode.h, struct drm_mode_create_blob.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct CreateBlob {
    data: u64,
    length: u32,
    blob_id: u32,
}

/// drm/drm_mode.h, struct drm_mode_destroy_blob.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct DestroyBlob {
    blob_id: u32,
}

pub const CRTC: u32 = 0xcccccccc;
pub const CONNECTOR: u32 = 0xc0c0c0c0;
pub const PLANE: u32 = 0xeeeeeeee;
pub const VRR_ENABLED: &str = "VRR_ENABLED";
pub const VRR_CAPABLE: &str = "vrr_capable";
pub const HDR_OUTPUT_METADATA: &str = "HDR_OUTPUT_METADATA";
pub const COLORSPACE: &str = "Colorspace";
pub const MAX_BPC: &str = "max bpc";
pub const EDID: &str = "EDID";
pub const COLOR_PIPELINE: &str = "COLOR_PIPELINE";
pub const COLOR_ENCODING: &str = "COLOR_ENCODING";
pub const COLOR_RANGE: &str = "COLOR_RANGE";
pub type Properties = BTreeMap<String, Property>;
#[derive(Debug)]
pub struct Property {
    pub id: u32,
    pub value: u64,
    pub flags: u32,
    pub values: Vec<u64>,
    pub enums: Vec<(u64, String)>,
}

impl Property {
    pub fn kind(&self) -> &'static str {
        match self.flags & (0xffc0 | 0x3a) {
            2 => "range",
            8 => "enum",
            16 => "blob",
            32 => "bitmask",
            64 => "object",
            128 => "signed range",
            _ => "unknown",
        }
    }
}

pub fn name(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.split(|v| *v == 0).next().unwrap_or_default()).into_owned()
}

impl Card {
    pub fn properties(&self, id: u32, kind: u32) -> io::Result<Properties> {
        let mut q = ObjProps {
            obj_id: id,
            obj_type: kind,
            ..Default::default()
        };
        let mut ids = Vec::<u32>::new();
        let mut vals = Vec::<u64>::new();
        snapshot!(self, 0xb9, q;
            count_props => props_ptr: ids,
            count_props => prop_values_ptr: vals
        );
        let mut result = Properties::new();
        for (id, value) in ids.into_iter().zip(vals) {
            let (name, p) = self.property(id, value)?;
            result.insert(name, p);
        }
        Ok(result)
    }

    pub(super) fn property(&self, id: u32, value: u64) -> io::Result<(String, Property)> {
        let mut q = PropInfo {
            prop_id: id,
            ..Default::default()
        };
        let mut values = vec![];
        let mut entries = Vec::<EnumEntry>::new();
        snapshot!(self, 0xaa, q;
            count_values => values_ptr: values,
            count_enum_blobs => enum_blob_ptr: entries
        );
        let enums = entries.iter().map(|e| (e.value, name(&e.name))).collect();
        Ok((
            name(&q.name),
            Property {
                id,
                value,
                flags: q.flags,
                values,
                enums,
            },
        ))
    }

    pub fn property_blob(&self, props: &Properties, key: &str) -> io::Result<Option<Vec<u8>>> {
        props
            .get(key)
            .filter(|p| p.kind() == "blob" && p.value != 0)
            .map(|p| self.blob(u32::try_from(p.value).map_err(|_| invalid())?))
            .transpose()
    }

    pub fn blob(&self, id: u32) -> io::Result<Vec<u8>> {
        let mut q = GetBlob {
            blob_id: id,
            ..Default::default()
        };
        let mut bytes = vec![];
        snapshot!(self, 0xac, q;
            length => data: bytes
        );
        Ok(bytes)
    }

    pub fn create_blob(&self, data: &[u8]) -> io::Result<u32> {
        let mut q = CreateBlob {
            length: data.len().try_into().map_err(|_| invalid())?,
            data: data.as_ptr() as u64,
            blob_id: 0,
        };
        self.rw(0xbd, &mut q)?;
        Ok(q.blob_id)
    }

    pub fn mode_blob(&self, mode: &Mode) -> io::Result<u32> {
        // SAFETY: Mode has no padding; all 68 bytes belong to initialized integer fields.
        self.create_blob(unsafe {
            std::slice::from_raw_parts((mode as *const Mode).cast(), size_of::<Mode>())
        })
    }

    pub fn destroy_blob(&self, id: u32) -> io::Result<()> {
        self.rw(0xbe, &mut DestroyBlob { blob_id: id })
    }
}
