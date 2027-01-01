//! A recording KMS device for the first-commit tests. It applies the kernel's modeset
//! rules: without ALLOW_MODESET, a request that needs a modeset fails like `EINVAL`.
use super::Device;
use std::{cell::RefCell, collections::BTreeMap, io};
use stilra_sys_display::drm::{self, Properties, Property};

pub const CRTC: u32 = 40;
pub const CONNECTOR: u32 = 50;
pub const PLANE: u32 = 60;

/// Property IDs: (object, ID, name).
const LAYOUT: [(u32, u32, &str); 9] = [
    (CRTC, 1, "ACTIVE"),
    (CRTC, 2, "MODE_ID"),
    (CRTC, 3, drm::VRR_ENABLED),
    (CONNECTOR, 4, "CRTC_ID"),
    (CONNECTOR, 5, "link-status"),
    (CONNECTOR, 6, drm::COLORSPACE),
    (CONNECTOR, 7, drm::MAX_BPC),
    (CONNECTOR, 8, drm::HDR_OUTPUT_METADATA),
    (PLANE, 9, "FB_ID"),
];

pub type Request = BTreeMap<(u32, u32), u64>;

/// Which InfoFrame changes the driver turns into a modeset.
#[derive(Clone, Copy, PartialEq)]
pub enum Driver {
    /// amdgpu: only entering or leaving HDR metadata.
    Amdgpu,
    /// i915: any change of the InfoFrame contents.
    I915,
}

#[derive(Debug, PartialEq)]
pub struct Commit {
    pub flags: u32,
    pub accepted: bool,
    /// The commit performed a modeset.
    pub modeset: bool,
    /// Properties whose value changed, by name.
    pub changed: Vec<&'static str>,
}

pub struct Fake {
    driver: Driver,
    values: RefCell<Request>,
    blobs: RefCell<BTreeMap<u32, Vec<u8>>>,
    pub log: RefCell<Vec<Commit>>,
}

/// `struct drm_mode_modeinfo` bytes of a 640x480 mode at `hz`.
pub fn mode(hz: u32) -> Vec<u8> {
    let mut bytes = (1000 * hz).to_le_bytes().to_vec();
    for field in [640u16, 0, 0, 1000, 0, 480, 0, 0, 1000, 0] {
        bytes.extend(field.to_le_bytes());
    }
    for field in [hz, 0, 0] {
        bytes.extend(field.to_le_bytes());
    }
    bytes.extend(b"640x480\0".iter().chain(&[0; 24]));
    bytes
}

fn name(id: u32) -> &'static str {
    LAYOUT
        .iter()
        .find(|entry| entry.1 == id)
        .map_or("?", |e| e.2)
}

pub fn id(key: &str) -> u32 {
    LAYOUT
        .iter()
        .find(|entry| entry.2 == key)
        .expect("a property of the fake device")
        .1
}

impl Fake {
    /// An active link: the CRTC drives the connector with `mode`, `metadata` and `vrr`.
    pub fn new(
        driver: Driver,
        mode: Vec<u8>,
        metadata: Option<Vec<u8>>,
        color: (u64, u64),
    ) -> Self {
        let fake = Self {
            driver,
            values: RefCell::default(),
            blobs: RefCell::default(),
            log: RefCell::default(),
        };
        let mode = fake.create(mode);
        let metadata = metadata.map_or(0, |bytes| fake.create(bytes));
        for (key, value) in [
            ("ACTIVE", 1),
            ("MODE_ID", mode.into()),
            (drm::VRR_ENABLED, 0),
            ("CRTC_ID", CRTC.into()),
            ("link-status", 0),
            (drm::COLORSPACE, color.0),
            (drm::MAX_BPC, color.1),
            (drm::HDR_OUTPUT_METADATA, metadata.into()),
            ("FB_ID", 7),
        ] {
            let object = LAYOUT
                .iter()
                .find(|e| e.2 == key)
                .expect("a property of the fake device")
                .0;
            fake.values.borrow_mut().insert((object, id(key)), value);
        }
        fake
    }

    pub fn create(&self, bytes: Vec<u8>) -> u32 {
        let mut blobs = self.blobs.borrow_mut();
        let id = 100 + blobs.len() as u32;
        blobs.insert(id, bytes);
        id
    }

    pub fn value(&self, key: &str) -> u64 {
        let object = LAYOUT
            .iter()
            .find(|e| e.2 == key)
            .expect("a property of the fake device")
            .0;
        self.values.borrow()[&(object, id(key))]
    }

    fn bytes(&self, id: u64) -> Option<Vec<u8>> {
        u32::try_from(id)
            .ok()
            .and_then(|id| self.blobs.borrow().get(&id).cloned())
    }

    /// The kernel's `drm_atomic_crtc_needs_modeset` for one changed property.
    fn modesets(&self, key: &str, old: u64, new: u64) -> bool {
        match key {
            "FB_ID" | drm::VRR_ENABLED => false,
            "MODE_ID" => {
                let (a, b) = (self.bytes(old), self.bytes(new));
                !matches!((a, b), (Some(a), Some(b)) if super::same_timing(&a, &b))
            }
            drm::HDR_OUTPUT_METADATA => match self.driver {
                Driver::Amdgpu => (old == 0) != (new == 0),
                Driver::I915 => self.bytes(old) != self.bytes(new),
            },
            _ => true,
        }
    }
}

impl Device for Fake {
    type Request = Request;

    fn request(&self) -> Request {
        Request::new()
    }

    fn properties(&self, object: u32, _kind: u32) -> io::Result<Properties> {
        let values = self.values.borrow();
        Ok(LAYOUT
            .iter()
            .filter(|entry| entry.0 == object)
            .map(|&(object, id, key)| {
                let property = Property {
                    id,
                    value: values[&(object, id)],
                    flags: 0,
                    values: vec![],
                    enums: vec![],
                };
                (key.to_owned(), property)
            })
            .collect())
    }

    fn blob(&self, id: u32) -> io::Result<Vec<u8>> {
        self.bytes(id.into())
            .ok_or_else(|| io::Error::other("no blob"))
    }

    fn set(&self, request: &mut Request, object: u32, id: u32, value: u64) -> io::Result<()> {
        request.insert((object, id), value);
        Ok(())
    }

    fn commit(&self, request: &Request, flags: u32, _token: u64) -> io::Result<()> {
        let mut values = self.values.borrow_mut();
        let changed: Vec<_> = request
            .iter()
            .filter(|(at, value)| values[*at] != **value)
            .map(|(at, value)| (*at, name(at.1), values[at], *value))
            .collect();
        let modeset = changed
            .iter()
            .any(|&(_, key, old, new)| self.modesets(key, old, new));
        let accepted = !modeset || flags & drm::ALLOW_MODESET != 0;
        self.log.borrow_mut().push(Commit {
            flags,
            accepted,
            modeset: accepted && modeset && flags & drm::TEST_ONLY == 0,
            changed: changed.iter().map(|change| change.1).collect(),
        });
        if !accepted {
            return Err(io::Error::from_raw_os_error(22));
        }
        if flags & drm::TEST_ONLY == 0 {
            for (at, _, _, value) in changed {
                values.insert(at, value);
            }
        }
        Ok(())
    }
}
