//! The formats and sizes a stream offers the portal.

use super::Stream;
use crate::capture::{hdr_stream::XR30, ring};

/// DRM fourcc of the SDR stream format: little-endian B, G, R, X bytes.
pub(crate) const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

/// DRM_FORMAT_MOD_LINEAR, the only modifier of udmabuf slots.
pub(crate) const LINEAR: u64 = 0;

impl Stream {
    /// Send constraints, format, modifier, policy and done with the next serial.
    pub(crate) fn negotiate(&mut self, keepalive_ms: u32) {
        let object = &self.object;
        object.constraints(
            self.size.0 as u32,
            self.size.1 as u32,
            self.max.0 as u32,
            self.max.1 as u32,
        );
        object.format(XRGB8888);

        if self.pq_offered {
            object.format(XR30);
        }

        // udmabuf slots are plain linear memory.
        if self.dmabuf && ring::udmabuf_usable() {
            object.modifier(XRGB8888, (LINEAR >> 32) as u32, LINEAR as u32);
        }

        // Per-app keepalive arrives with the app keys.
        object.policy(self.dmabuf.into(), keepalive_ms);
        self.serial += 1;
        object.done(self.serial);
    }
}
