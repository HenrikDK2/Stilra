//! Hardware-independent storage, timing and image descriptions.

/// Pixel coordinates. Viewports may extend beyond the output; scissors must be inside.
#[derive(Clone, Copy)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Images needed by capture clients, independent of the display encoding.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum CapturePlanes {
    #[default]
    Disabled,
    Scene,
    SceneAndPq,
}

/// Parameters of the unified 10-bpc Gamma 2.2 HDR compositing space (`1.0 = peak_comp`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrSceneParams {
    /// Compositing peak in cd/m²: `max(output.luminance.max, output.luminance.reference_white)`.
    pub peak_comp: f32,
    /// SDR white encoded in Gamma 2.2 `H`: `(W_out / peak_comp)^(1/2.2)`.
    pub sdr_white_g22: f32,
    /// `M_sdr_to_dst * (W_out / peak_comp)` in `.xyz`; optional destination luminance
    /// weights (`dst_y`) in `.w` for luminance-preserving gamut compression.
    pub sdr_to_hdr: [[f32; 4]; 3],
}

impl HdrSceneParams {
    /// Converts premultiplied SDR Gamma 2.2 RGBA into premultiplied Gamma 2.2 `H` RGBA
    /// (for solid fills and rounded borders).
    pub fn sdr_rgba_to_hdr(self, rgba: [f32; 4]) -> [f32; 4] {
        let alpha = rgba[3].clamp(0.0, 1.0);
        if alpha <= 0.0 {
            return [0.0; 4];
        }

        let lin = [0, 1, 2].map(|i| (rgba[i] / alpha).clamp(0.0, 1.0).powf(2.2));
        let mut h = [0, 1, 2].map(|r| {
            let row = self.sdr_to_hdr[r];
            row[0] * lin[0] + row[1] * lin[1] + row[2] * lin[2]
        });

        if h.iter().any(|&v| !(0.0..=1.0).contains(&v)) {
            let dst_y = [
                self.sdr_to_hdr[0][3],
                self.sdr_to_hdr[1][3],
                self.sdr_to_hdr[2][3],
            ];
            h = compress_gamut(h, dst_y);
        }

        let enc = h.map(|c| c.clamp(0.0, 1.0).powf(1.0 / 2.2) * alpha);
        [enc[0], enc[1], enc[2], alpha]
    }
}

fn compress_gamut(rgb: [f32; 3], dst_y: [f32; 3]) -> [f32; 3] {
    if dst_y[0] + dst_y[1] + dst_y[2] <= 0.0 {
        return rgb.map(|channel| channel.clamp(0.0, 1.0));
    }

    let y = dst_y[0] * rgb[0] + dst_y[1] * rgb[1] + dst_y[2] * rgb[2];
    let neutral = y.clamp(0.0, 1.0);
    if neutral <= 0.0 || neutral >= 1.0 {
        return [neutral; 3];
    }

    let mut gain = 1.0_f32;
    for channel in rgb {
        if channel < 0.0 {
            gain = gain.min(neutral / (y - channel));
        } else if channel > 1.0 {
            gain = gain.min((1.0 - neutral) / (channel - y));
        }
    }

    rgb.map(|channel| (neutral + gain * (channel - y)).clamp(0.0, 1.0))
}

/// Canvas storage, grouped by the owners that release it.
/// ```
/// # fn sample(canvas: &impl stilra_sys_vulkan_api::vk::RenderCanvas) {
/// let bytes = canvas.memory().swapchain;
/// # }
/// ```
pub struct CanvasMemory {
    pub canvas: usize,
    pub swapchain: usize,
    pub backdrops: usize,
    pub output_stage: usize,
    pub uploads: usize,
    pub capture: usize,
    pub retired_textures: usize,
    /// Pooled, cached and retired effect image allocations; overlap `backdrops`.
    pub effect_allocations: [usize; 3],
    /// Upload-ring capacity, included in `uploads`.
    pub upload_ring: usize,
    /// Pending, in-flight, free and spare commit capacities, included in `uploads`.
    pub commit_capacities: [usize; 4],
}

/// Device allocation backing a live cached texture.
/// ```
/// # fn sample(canvas: &impl stilra_sys_vulkan_api::vk::RenderCanvas) {
/// for texture in canvas.texture_memory() {
///     println!("{}: {}", texture.id, texture.bytes);
/// }
/// # }
/// ```
pub struct TextureMemory {
    pub id: u32,
    pub size: (u32, u32),
    pub bytes: usize,
}

/// Driver estimate for a Vulkan memory heap with budget support.
/// ```
/// # fn sample(canvas: &impl stilra_sys_vulkan_api::vk::RenderCanvas) {
/// for heap in canvas.heap_memory() {
///     println!("{}: {} / {}", heap.index, heap.usage, heap.budget);
/// }
/// # }
/// ```
pub struct HeapMemory {
    pub index: u32,
    pub usage: u64,
    pub budget: u64,
}

/// Why an allocation exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Scanout,
    ClientImport,
    ShmUpload,
    RenderTargets,
    Staging,
    Cursor,
    Other,
}

const COUNT: usize = 7;

impl Category {
    pub const ALL: [Category; COUNT] = [
        Category::Scanout,
        Category::ClientImport,
        Category::ShmUpload,
        Category::RenderTargets,
        Category::Staging,
        Category::Cursor,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Scanout => "scanout",
            Category::ClientImport => "client import",
            Category::ShmUpload => "shm upload",
            Category::RenderTargets => "render targets",
            Category::Staging => "staging",
            Category::Cursor => "cursor",
            Category::Other => "other",
        }
    }

    /// Key of the profile gauge (`vram.sim.tags.KEY.*`).
    pub fn key(self) -> &'static str {
        match self {
            Category::Scanout => "scanout",
            Category::ClientImport => "client_import",
            Category::ShmUpload => "texture_cache",
            Category::RenderTargets => "render_targets",
            Category::Staging => "staging",
            Category::Cursor => "cursor",
            Category::Other => "other",
        }
    }
}

/// GPU interval and its optional calibration to Linux monotonic time.
///
/// ```no_run
/// # fn read(canvas: &mut impl stilra_sys_vulkan_api::vk::RenderCanvas) {
/// canvas.gpu_timings(|timing| println!("{}: {} ns", timing.stage, timing.duration_ns));
/// # }
/// ```
#[derive(Clone, Copy)]
pub struct GpuTiming {
    pub stage: &'static str,
    pub duration_ns: u64,
    pub start_ns: Option<u64>,
    pub uncertainty_ns: Option<u64>,
    pub calibrated: bool,
    pub surface: u32,
    pub start_tick: u64,
    pub end_tick: u64,
}

/// Host timing of a measured queue submission, in monotonic nanoseconds.
/// ```
/// # fn report(canvas: &impl stilra_sys_vulkan_api::vk::RenderCanvas) {
/// if let Some(submit) = canvas.gpu_submit_timing() {
///     println!("queue call: {} ns", submit.queued_ns - submit.submit_ns);
/// }
/// # }
/// ```
#[derive(Clone, Copy, Default)]
pub struct GpuSubmitTiming {
    pub submit_ns: u64,
    pub queued_ns: u64,
    pub exported_ns: u64,
    pub export_ns: u64,
    pub dependencies: usize,
    pub probe_signal_bounds: Option<(u64, u64)>,
}

/// CPU duration in a Vulkan graphics pipeline build or a renderer cache lookup.
/// ```
/// # fn report(timing: stilra_sys_vulkan_api::vk::PipelineTiming) {
/// println!("pipeline activity at {} ns", timing.start_ns);
/// # }
/// ```
pub struct PipelineTiming {
    pub context: u64,
    pub start_ns: u64,
    pub duration_ns: u64,
    pub cache: Option<(bool, u32, u64)>,
}

/// A failed probe step.
#[derive(Debug)]
pub struct ProbeFailure {
    /// `memfd`, `udmabuf`, `import`, `copy`, `readback` or `compare`.
    pub step: &'static str,
    pub error: std::io::Error,
}

impl std::fmt::Display for ProbeFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.step, self.error)
    }
}

/// What happened to the global-priority request, logged once at device open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlobalPriority {
    /// The `vk-global-priority` switch is off.
    Off,
    /// The device lacks the extension.
    Unsupported,
    /// Device creation succeeded with a REALTIME or HIGH queue.
    Granted,
    /// Device creation failed with the request (`VkResult` code, usually
    /// `VK_ERROR_NOT_PERMITTED_KHR`); the device was created with the default priority.
    Denied(i32),
    /// The process never had `CAP_SYS_NICE` (no wrapper): the default queue, unrequested.
    Missing,
    /// `CAP_SYS_NICE` was already dropped (a recreated device): the default queue.
    Dropped,
}

impl GlobalPriority {
    /// Short name for logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Unsupported => "unsupported",
            Self::Granted => "granted",
            Self::Denied(_) => "denied",
            Self::Missing => "missing",
            Self::Dropped => "dropped",
        }
    }

    /// Numeric tag for profiler captures: 0 off, 1 unsupported, 2 granted, 3 denied,
    /// 4 missing, 5 dropped.
    pub fn tag(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::Unsupported => 1,
            Self::Granted => 2,
            Self::Denied(_) => 3,
            Self::Missing => 4,
            Self::Dropped => 5,
        }
    }

    /// Whether elevated priority was wanted and the queue fell back to the default priority.
    pub fn fell_back(self) -> bool {
        matches!(self, Self::Denied(_) | Self::Missing | Self::Dropped)
    }
}
