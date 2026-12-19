use super::{Card, Mode, array, invalid};
use std::{collections::BTreeMap, io};

// drm/drm.h request numbers passed to `Card::rw`.
const DRM_IOCTL_MODE_GETPROPERTY_NR: usize = 0xaa;
const DRM_IOCTL_MODE_GETPROPBLOB_NR: usize = 0xac;
const DRM_IOCTL_MODE_OBJ_GETPROPERTIES_NR: usize = 0xb9;
const DRM_IOCTL_MODE_CREATEPROPBLOB_NR: usize = 0xbd;
const DRM_IOCTL_MODE_DESTROYPROPBLOB_NR: usize = 0xbe;

// drm/drm_mode.h property type flags.
const DRM_MODE_PROP_RANGE: u32 = 1 << 1;
const DRM_MODE_PROP_ENUM: u32 = 1 << 3;
pub const DRM_MODE_PROP_BLOB: u32 = 1 << 4;
const DRM_MODE_PROP_BITMASK: u32 = 1 << 5;
const DRM_MODE_PROP_LEGACY_TYPE: u32 =
    DRM_MODE_PROP_RANGE | DRM_MODE_PROP_ENUM | DRM_MODE_PROP_BLOB | DRM_MODE_PROP_BITMASK;
const DRM_MODE_PROP_EXTENDED_TYPE: u32 = 0x0000_ffc0;
const DRM_MODE_PROP_OBJECT: u32 = drm_mode_prop_type(1);
const DRM_MODE_PROP_SIGNED_RANGE: u32 = drm_mode_prop_type(2);

/// drm/drm_mode.h `DRM_MODE_PROP_TYPE(n)`: an extended property type.
const fn drm_mode_prop_type(index: u32) -> u32 {
    index << 6
}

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

/// drm/drm_mode.h `DRM_MODE_OBJECT_CRTC`.
pub const CRTC: u32 = 0xcccccccc;
/// drm/drm_mode.h `DRM_MODE_OBJECT_CONNECTOR`.
pub const CONNECTOR: u32 = 0xc0c0c0c0;
/// drm/drm_mode.h `DRM_MODE_OBJECT_PLANE`.
pub const PLANE: u32 = 0xeeeeeeee;

// Property names used by the compositor.
pub const VRR_ENABLED: &str = "VRR_ENABLED";
pub const VRR_CAPABLE: &str = "vrr_capable";
pub const HDR_OUTPUT_METADATA: &str = "HDR_OUTPUT_METADATA";
pub const COLORSPACE: &str = "Colorspace";
pub const MAX_BPC: &str = "max bpc";
pub const EDID: &str = "EDID";
pub const COLOR_PIPELINE: &str = "COLOR_PIPELINE";
pub const COLOR_ENCODING: &str = "COLOR_ENCODING";
pub const COLOR_RANGE: &str = "COLOR_RANGE";
pub const LINK_STATUS: &str = "link-status";

/// Properties of one KMS object, keyed by property name.
pub type Properties = BTreeMap<String, Property>;

/// One property of a KMS object with its current value.
#[derive(Debug)]
pub struct Property {
    pub id: u32,
    pub value: u64,
    /// drm/drm_mode.h `DRM_MODE_PROP_*` flags.
    pub flags: u32,
    /// Range bounds, or object type for object properties.
    pub values: Vec<u64>,
    /// Enum and bitmask entries as (value, name).
    pub enums: Vec<(u64, String)>,
}

impl Property {
    pub fn kind(&self) -> &'static str {
        match self.flags & (DRM_MODE_PROP_EXTENDED_TYPE | DRM_MODE_PROP_LEGACY_TYPE) {
            DRM_MODE_PROP_RANGE => "range",
            DRM_MODE_PROP_ENUM => "enum",
            DRM_MODE_PROP_BLOB => "blob",
            DRM_MODE_PROP_BITMASK => "bitmask",
            DRM_MODE_PROP_OBJECT => "object",
            DRM_MODE_PROP_SIGNED_RANGE => "signed range",
            _ => "unknown",
        }
    }
}

/// Decode a NUL-padded kernel name field, replacing invalid UTF-8.
pub fn name(bytes: &[u8]) -> String {
    let until_nul = bytes.split(|&byte| byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(until_nul).into_owned()
}

impl Card {
    /// Properties of the object `id`, whose type `kind` is `CRTC`, `CONNECTOR` or `PLANE`.
    pub fn properties(&self, id: u32, kind: u32) -> io::Result<Properties> {
        let mut query = ObjProps {
            obj_id: id,
            obj_type: kind,
            ..Default::default()
        };

        let mut ids = Vec::<u32>::new();
        let mut values = Vec::<u64>::new();
        snapshot!(self, DRM_IOCTL_MODE_OBJ_GETPROPERTIES_NR, query;
            count_props => props_ptr: ids,
            count_props => prop_values_ptr: values
        );

        let mut result = Properties::new();

        for (id, value) in ids.into_iter().zip(values) {
            let (name, property) = self.property(id, value)?;
            result.insert(name, property);
        }

        Ok(result)
    }

    pub(super) fn property(&self, id: u32, value: u64) -> io::Result<(String, Property)> {
        let mut query = PropInfo {
            prop_id: id,
            ..Default::default()
        };

        let mut values = vec![];
        let mut entries = Vec::<EnumEntry>::new();
        snapshot!(self, DRM_IOCTL_MODE_GETPROPERTY_NR, query;
            count_values => values_ptr: values,
            count_enum_blobs => enum_blob_ptr: entries
        );

        let enums = entries
            .iter()
            .map(|entry| (entry.value, name(&entry.name)))
            .collect();

        Ok((
            name(&query.name),
            Property {
                id,
                value,
                flags: query.flags,
                values,
                enums,
            },
        ))
    }

    pub fn property_blob(&self, props: &Properties, key: &str) -> io::Result<Option<Vec<u8>>> {
        props
            .get(key)
            .filter(|property| property.kind() == "blob" && property.value != 0)
            .map(|property| self.blob(u32::try_from(property.value).map_err(|_| invalid())?))
            .transpose()
    }

    pub fn blob(&self, id: u32) -> io::Result<Vec<u8>> {
        let mut query = GetBlob {
            blob_id: id,
            ..Default::default()
        };

        let mut bytes = vec![];
        snapshot!(self, DRM_IOCTL_MODE_GETPROPBLOB_NR, query;
            length => data: bytes
        );

        Ok(bytes)
    }

    pub fn create_blob(&self, data: &[u8]) -> io::Result<u32> {
        let mut request = CreateBlob {
            length: data.len().try_into().map_err(|_| invalid())?,
            data: data.as_ptr() as u64,
            blob_id: 0,
        };

        self.rw(DRM_IOCTL_MODE_CREATEPROPBLOB_NR, &mut request)?;

        Ok(request.blob_id)
    }

    pub fn mode_blob(&self, mode: &Mode) -> io::Result<u32> {
        // SAFETY: `mode` is a live shared borrow for the slice lifetime. Mode is repr(C)
        // with no padding, so all 68 bytes belong to initialized integer fields.
        let bytes =
            unsafe { std::slice::from_raw_parts((mode as *const Mode).cast(), size_of::<Mode>()) };
        self.create_blob(bytes)
    }

    pub fn destroy_blob(&self, id: u32) -> io::Result<()> {
        self.rw(
            DRM_IOCTL_MODE_DESTROYPROPBLOB_NR,
            &mut DestroyBlob { blob_id: id },
        )
    }
}
