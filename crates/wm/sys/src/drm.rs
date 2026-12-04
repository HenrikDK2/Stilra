//! Linux DRM/KMS primary-node interface (x86_64).
use std::{
    collections::BTreeMap,
    ffi::c_void,
    fs::{File, OpenOptions},
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, BorrowedFd},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
    fn mmap(
        addr: *mut c_void,
        len: usize,
        prot: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
}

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

/// drm/drm_mode.h, struct drm_mode_atomic.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct Atomic {
    flags: u32,
    count_objs: u32,
    objs_ptr: u64,
    count_props_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    reserved: u64,
    user_data: u64,
}

/// drm/drm_mode.h, struct drm_mode_create_dumb.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct DumbInfo {
    pub height: u32,
    pub width: u32,
    pub bpp: u32,
    pub flags: u32,
    pub handle: u32,
    pub pitch: u32,
    pub size: u64,
}

/// drm/drm_mode.h, struct drm_mode_map_dumb.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct MapDumb {
    handle: u32,
    pad: u32,
    offset: u64,
}

/// drm/drm_mode.h, struct drm_mode_destroy_dumb.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct DestroyDumb {
    handle: u32,
}

/// drm/drm_mode.h, struct drm_mode_fb_cmd2.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
pub struct Framebuffer {
    pub fb_id: u32,
    pub width: u32,
    pub height: u32,
    pub pixel_format: u32,
    pub flags: u32,
    pub handles: [u32; 4],
    pub pitches: [u32; 4],
    pub offsets: [u32; 4],
    pub modifier: [u64; 4],
}

/// drm/drm.h, struct drm_set_client_cap.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct ClientCap {
    capability: u64,
    value: u64,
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
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid KMS data or length")
}
fn array<T: Default + Clone>(n: u32) -> io::Result<Vec<T>> {
    let n = n as usize;
    if n * size_of::<T>() > 64 * 1024 * 1024 {
        return Err(invalid());
    }
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(io::Error::other)?;
    v.resize(n, T::default());
    Ok(v)
}
// KMS count/fill queries may race hotplug. Repeat the entire snapshot if any array grew.
macro_rules! snapshot {
    ($dev:expr, $nr:expr, $q:ident; $($count:ident => $ptr:ident : $v:ident),+) => {
        loop {
            $(
                $q.$count = $v.len() as u32;
                $q.$ptr = $v.as_mut_ptr() as u64;
            )+
            $dev.rw($nr, &mut $q)?;
            if $(($q.$count as usize <= $v.len()))&&+ {
                $($v.truncate($q.$count as usize);)+
                break;
            }
            $($v = array($q.$count)?;)+
        }
    }
}

#[derive(Clone)]
pub struct Card(std::sync::Arc<File>);
impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
impl Card {
    pub fn open(path: impl AsRef<Path>, writable: bool) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(writable)
            .custom_flags(0o4000)
            .open(path)?;
        super::device::check_node(&file, 226)?;
        Ok(Self(file.into()))
    }
    fn call<T>(&self, request: usize, q: &mut T) -> io::Result<()> {
        // SAFETY: private call sites pair each ioctl with its UAPI type; nested pointers refer to live buffers of the supplied lengths.
        if unsafe { ioctl(self.0.as_raw_fd(), request, q as *mut T) } < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    fn rw<T>(&self, nr: usize, q: &mut T) -> io::Result<()> {
        self.call(0xc0006400 | (size_of::<T>() << 16) | nr, q)
    }
    fn client_cap(&self, capability: u64) -> io::Result<()> {
        self.call(
            0x4010640d,
            &mut ClientCap {
                capability,
                value: 1,
            },
        )
    }
    /// DRM_IOCTL_WAIT_VBLANK with RELATIVE|EVENT queues a one-shot, without blocking.
    pub fn next_vblank(&self, pipe: u32, cookie: u64) -> io::Result<()> {
        if pipe > 31 {
            return Err(invalid());
        }
        // Request and reply share a 24-byte LP64 union. Input is type, sequence and signal cookie.
        let mut request = [
            u64::from(0x04000001 | (pipe << 1)) | (1u64 << 32),
            cookie,
            0,
        ];
        self.rw(0x3a, &mut request)
    }
    pub fn monotonic_timestamps(&self) -> io::Result<bool> {
        let mut cap = ClientCap {
            capability: 6,
            value: 0,
        };
        self.rw(0x0c, &mut cap)?;
        Ok(cap.value != 0)
    }
    pub fn universal_planes(&self) -> io::Result<()> {
        self.client_cap(2)
    }
    pub fn atomic(&self) -> io::Result<()> {
        self.client_cap(3)
    }
    pub fn color_pipeline(&self) -> io::Result<()> {
        self.client_cap(7)
    }
    pub fn set_master(&self) -> io::Result<()> {
        self.call(0x641e, &mut ())
    }
    pub fn drop_master(&self) -> io::Result<()> {
        self.call(0x641f, &mut ())
    }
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
    fn property(&self, id: u32, value: u64) -> io::Result<(String, Property)> {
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
    pub fn create_dumb(&self, width: u32, height: u32, bpp: u32) -> io::Result<Dumb<'_>> {
        let mut info = DumbInfo {
            width,
            height,
            bpp,
            ..Default::default()
        };
        self.rw(0xb2, &mut info)?;
        Ok(Dumb { card: self, info })
    }
    pub fn add_fb2(&self, mut fb: Framebuffer) -> io::Result<u32> {
        self.rw(0xb8, &mut fb)?;
        Ok(fb.fb_id)
    }
    pub fn remove_fb(&self, mut id: u32) -> io::Result<()> {
        self.rw(0xaf, &mut id)
    }
    pub fn read_events<'a>(&self, buf: &'a mut [u8]) -> io::Result<Events<'a>> {
        let n = self.0.as_ref().read(buf)?;
        Ok(Events(&buf[..n]))
    }
}
pub struct Dumb<'a> {
    card: &'a Card,
    info: DumbInfo,
}
impl Dumb<'_> {
    pub fn handle(&self) -> u32 {
        self.info.handle
    }
    pub fn pitch(&self) -> u32 {
        self.info.pitch
    }
    pub fn size(&self) -> u64 {
        self.info.size
    }
    pub fn map(&mut self) -> io::Result<DumbMapping<'_>> {
        self.map_vma()
    }
    /// Consume the handle. Linux retains the GEM object through the VMA and framebuffer.
    pub fn into_mapping(mut self) -> io::Result<DumbMapping<'static>> {
        self.map_vma()
    }
    fn map_vma<'a>(&mut self) -> io::Result<DumbMapping<'a>> {
        let mut q = MapDumb {
            handle: self.info.handle,
            ..Default::default()
        };
        self.card.rw(0xb3, &mut q)?;
        let len = self.info.size as usize;
        // SAFETY: kernel validates fd, size and offset and selects the address. No Rust references into scanout memory are created.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                3,
                1,
                self.card.0.as_raw_fd(),
                q.offset as i64,
            )
        };
        if ptr as isize == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(DumbMapping {
                ptr,
                len,
                _exclusive: std::marker::PhantomData,
            })
        }
    }
    pub fn destroy(mut self) -> io::Result<()> {
        self.card.rw(
            0xb4,
            &mut DestroyDumb {
                handle: self.info.handle,
            },
        )?;
        self.info.handle = 0;
        Ok(())
    }
}
impl Drop for Dumb<'_> {
    fn drop(&mut self) {
        if self.info.handle != 0 {
            let _ = self.card.rw(
                0xb4,
                &mut DestroyDumb {
                    handle: self.info.handle,
                },
            );
        }
    }
}
pub struct DumbMapping<'a> {
    _exclusive: std::marker::PhantomData<&'a mut ()>,
    ptr: *mut c_void,
    len: usize,
}
impl DumbMapping<'_> {
    pub fn write(&mut self, offset: usize, bytes: &[u8]) -> io::Result<()> {
        if offset.checked_add(bytes.len()).is_none_or(|n| n > self.len) {
            return Err(invalid());
        }
        // SAFETY: destination lies within this live device mapping; source is disjoint Rust-owned storage.
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.ptr.cast::<u8>().add(offset),
                bytes.len(),
            )
        };
        Ok(())
    }
}
impl Drop for DumbMapping<'_> {
    fn drop(&mut self) {
        // SAFETY: owns exactly this mmap range.
        unsafe {
            munmap(self.ptr, self.len);
        }
    }
}

fn field<const N: usize>(b: &[u8], off: usize) -> io::Result<[u8; N]> {
    b.get(off..)
        .and_then(|s| s.get(..N))
        .and_then(|s| s.try_into().ok())
        .ok_or_else(invalid)
}
fn word(b: &[u8], off: usize) -> io::Result<u32> {
    Ok(u32::from_ne_bytes(field(b, off)?))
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

pub const PAGE_FLIP_EVENT: u32 = 1;
pub const PAGE_FLIP_ASYNC: u32 = 2;
pub const TEST_ONLY: u32 = 0x100;
pub const NONBLOCK: u32 = 0x200;
pub const ALLOW_MODESET: u32 = 0x400;

/// A scalar property validated once during setup, scoped to its DRM file.
pub struct ScalarProperty<'a> {
    card: &'a Card,
    id: u32,
}
impl Card {
    pub fn scalar_property(&self, id: u32) -> io::Result<ScalarProperty<'_>> {
        let (key, _) = self.property(id, 0)?;
        if !matches!(
            key.as_str(),
            "ACTIVE"
                | "GAMMA_LUT"
                | "DEGAMMA_LUT"
                | "CTM"
                | "MODE_ID"
                | "CRTC_ID"
                | "FB_ID"
                | "CRTC_X"
                | "CRTC_Y"
                | "CRTC_W"
                | "CRTC_H"
                | "SRC_X"
                | "SRC_Y"
                | "SRC_W"
                | "SRC_H"
                | "rotation"
                | "alpha"
                | "zpos"
                | "pixel blend mode"
                | "IN_FENCE_FD"
                | "FB_DAMAGE_CLIPS"
                | VRR_ENABLED
                | HDR_OUTPUT_METADATA
                | COLORSPACE
                | MAX_BPC
                | COLOR_PIPELINE
                | COLOR_ENCODING
                | COLOR_RANGE
        ) {
            return Err(io::Error::other("unsupported atomic scalar property"));
        }
        Ok(ScalarProperty { card: self, id })
    }
    pub fn atomic_request(&self) -> AtomicRequest {
        AtomicRequest {
            card: self.clone(),
            objects: vec![],
            counts: vec![],
            properties: vec![],
            values: vec![],
        }
    }
}
#[derive(Clone)]
pub struct AtomicRequest {
    card: Card,
    objects: Vec<u32>,
    counts: Vec<u32>,
    properties: Vec<u32>,
    values: Vec<u64>,
}
impl AtomicRequest {
    /// Replacing a value in an existing request and submitting it are allocation-free.
    pub fn set(
        &mut self,
        object: u32,
        property: &ScalarProperty<'_>,
        value: u64,
    ) -> io::Result<()> {
        if !std::sync::Arc::ptr_eq(&self.card.0, &property.card.0) {
            return Err(io::Error::other("property belongs to a different DRM file"));
        }
        let mut start = 0;
        for (i, &id) in self.objects.iter().enumerate() {
            let end = start + self.counts[i] as usize;
            if id == object {
                if let Some(j) = self.properties[start..end]
                    .iter()
                    .position(|&p| p == property.id)
                {
                    self.values[start + j] = value
                } else {
                    self.counts[i] = self.counts[i].checked_add(1).ok_or_else(invalid)?;
                    self.properties.insert(end, property.id);
                    self.values.insert(end, value);
                }
                return Ok(());
            }
            start = end;
        }
        self.objects.push(object);
        self.counts.push(1);
        self.properties.push(property.id);
        self.values.push(value);
        Ok(())
    }
    pub fn commit(&self, flags: u32, user_data: u64) -> io::Result<()> {
        let mut q = Atomic {
            flags,
            count_objs: self.objects.len().try_into().map_err(|_| invalid())?,
            objs_ptr: self.objects.as_ptr() as u64,
            count_props_ptr: self.counts.as_ptr() as u64,
            props_ptr: self.properties.as_ptr() as u64,
            prop_values_ptr: self.values.as_ptr() as u64,
            user_data,
            reserved: 0,
        };
        self.card.rw(0xbc, &mut q)
    }
}

// drm/drm.h, drm_event and drm_event_vblank; unknown records are skipped by length.
pub struct Events<'a>(&'a [u8]);
#[derive(Debug)]
pub struct FlipEvent {
    pub page_flip: bool,
    pub user_data: u64,
    pub seconds: u32,
    pub microseconds: u32,
    pub sequence: u32,
    pub crtc: u32,
}
impl Iterator for Events<'_> {
    type Item = io::Result<FlipEvent>;
    fn next(&mut self) -> Option<Self::Item> {
        while !self.0.is_empty() {
            let bytes = std::mem::take(&mut self.0);
            let record = (|| {
                let kind = word(bytes, 0)?;
                let length = word(bytes, 4)? as usize;
                if length < 8 {
                    return Err(invalid());
                }
                let (r, tail) = bytes.split_at_checked(length).ok_or_else(invalid)?;
                self.0 = tail;
                if kind != 1 && kind != 2 {
                    return Ok(None);
                }
                Ok(Some(FlipEvent {
                    page_flip: kind == 2,
                    user_data: u64::from_ne_bytes(field(r, 8)?),
                    seconds: word(r, 16)?,
                    microseconds: word(r, 20)?,
                    sequence: word(r, 24)?,
                    crtc: word(r, 28)?,
                }))
            })();
            if let Some(event) = record.transpose() {
                return Some(event);
            }
        }
        None
    }
}
