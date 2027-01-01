//! What the renderer keeps of the client dma-bufs it samples in place.
use std::collections::{HashMap, HashSet};
use stilra_color::ColorDescription;
use stilra_sys_vulkan_canvas::DmabufTexture;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_buffer::dmabuf::yuv::conversion::Key;

/// How the Vulkan renderer draws a dma-buf it samples in place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sampling {
    /// Draw the buffer as is, scaled by an electrical RGB gain.
    Gain(f32),
    /// Draw an SDR shadow the GPU converts from the buffer each commit,
    /// and the buffer itself in output space on HDR outputs.
    Convert,
}

/// Imported client buffers, one entry per wl_buffer. Client swapchains reuse
/// two to four buffers, so each imports once.
#[derive(Default)]
pub struct Imports {
    /// `None` remembers a failed import; that buffer keeps the copier path.
    /// The conversion key of a Y'CbCr import rides along; a new key imports again.
    pub buffers: HashMap<WlBuffer, (Option<DmabufTexture>, Option<Key>)>,
    /// Retention state: destroyed attachments and LRU/idle usage timestamps.
    pub retention: Ages,
    /// Import outcome and surface id per first use, until the next compose
    /// moves them to the trace.
    pub events: Vec<(&'static str, u32)>,
    /// A compose ran; before the first, commits keep the copier path.
    pub composed: bool,
    /// How the renderer draws each surface it samples in place.
    pub stale: HashMap<u32, Sampling>,
    /// What the SDR shadow of each `Sampling::Convert` surface was drawn from.
    pub shadows: HashMap<u32, Drawn>,
    /// Half-float buffers read back as ten-bit PQ copies.
    pub reads: Reads,
    /// An import reported a lost device; the next compose falls back to lavapipe.
    pub lost: bool,
}

/// Use ages of the cached imports.
#[derive(Default)]
pub struct Ages {
    /// Destroyed protocol buffers still used by a current or deferred attachment.
    pub destroyed: Vec<WlBuffer>,
    /// Monotonic compose-frame counter incremented once per `purge`.
    pub tick: u64,
    /// Last `(compose_tick, monotonic_ns)` each cached buffer was imported, reused, or held.
    pub last_used: HashMap<WlBuffer, (u64, u64)>,
}

/// What a shadow texture holds, besides the buffer contents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    /// The source description it was converted from.
    pub source: ColorDescription,
    /// Destination SDR reference white in cd/m², encoded as `f32::to_bits`.
    pub white_bits: u32,
    /// Transparent: a linear-light overlay paints over its SDR backdrop.
    pub clear: bool,
    pub alpha: bool,
}

/// Surfaces whose next frame reads their buffer back, and the reads recorded.
#[derive(Default)]
pub struct Reads {
    pub wanted: HashSet<u32>,
    pub recorded: HashMap<u32, (WlBuffer, f32)>,
}

impl Reads {
    #[inline]
    pub fn forget(&mut self, id: u32) {
        self.wanted.remove(&id);
        self.recorded.remove(&id);
    }
}
