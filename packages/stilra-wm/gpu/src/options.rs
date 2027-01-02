use crate::Renderer;
use std::io::{Error, Result};
use std::os::unix::{fs::MetadataExt, process::CommandExt};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};
use stilra_sys_vulkan_api::vk::{RenderCanvas, RenderDevice};
use wm_core_api::phase::phase;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Software,
    #[default]
    Auto,
    Vulkan,
}

impl std::str::FromStr for Selection {
    type Err = &'static str;
    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        match value {
            "software" => Ok(Self::Software),
            "auto" => Ok(Self::Auto),
            "vulkan" => Ok(Self::Vulkan),
            _ => Err("expected --renderer software|vulkan|auto"),
        }
    }
}

/// Shown once per session when a display composes on lavapipe (no usable GPU, or
/// `--renderer software`).
pub const LAVAPIPE_NOTICE: &str = "No graphics card is available, so the screen is \
    drawn by the processor. Animations and video may be slow.";

/// Notice state: none, pending (the next frame shows it), shown.
static NOTICE: AtomicU8 = AtomicU8::new(0);
const NOTICE_PENDING: u8 = 1;
const NOTICE_SHOWN: u8 = 2;

/// The lavapipe notice is due: a display composes on lavapipe. Once per session.
pub fn notice_lavapipe() {
    // none (0) becomes pending; pending and shown stay.
    NOTICE.fetch_max(NOTICE_PENDING, Ordering::Relaxed);
}

/// Whether the lavapipe notice was shown this session.
#[cfg(feature = "testing")]
pub fn lavapipe_noticed() -> bool {
    NOTICE.load(Ordering::Relaxed) == NOTICE_SHOWN
}

/// Takes the pending lavapipe notice: true once, when it is due to show.
pub fn take_notice() -> bool {
    NOTICE
        .compare_exchange(
            NOTICE_PENDING,
            NOTICE_SHOWN,
            Ordering::Relaxed,
            Ordering::Relaxed,
        )
        .is_ok()
}

/// While set, opening a GPU fails (the fixture's `without_gpu`).
#[cfg(feature = "testing")]
static GPU_ABSENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "testing")]
pub fn set_gpu_absent(absent: bool) {
    GPU_ABSENT.store(absent, Ordering::Relaxed);
}

#[cfg(feature = "testing")]
pub fn gpu_absent() -> bool {
    GPU_ABSENT.load(Ordering::Relaxed)
}

/// While set, opening the software renderer after a loss fails (Mesa without lavapipe).
#[cfg(feature = "testing")]
static LAVAPIPE_ABSENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "testing")]
pub fn set_lavapipe_absent(absent: bool) {
    LAVAPIPE_ABSENT.store(absent, Ordering::Relaxed);
}

/// The render node of the dma-buf feedback and copier: `/dev/dri/renderD128`,
/// 0 (none) without one or with `WM_COPY_FLOW_NODE=0`.
pub fn device_number() -> Result<u64> {
    if stilra_sys::test_var!("WM_COPY_FLOW_NODE").as_deref() == Some("0".as_ref()) {
        return Ok(0);
    }

    match std::fs::metadata("/dev/dri/renderD128") {
        Ok(meta) => Ok(meta.rdev()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

impl Selection {
    /// Whether the GPU is tried first; lavapipe always composes otherwise. `auto`
    /// tries it on a real display (KMS), virtual outputs compose on lavapipe.
    pub(crate) fn wants_gpu(self, backend: &str) -> bool {
        self == Self::Vulkan || (self == Self::Auto && backend == "kms")
    }

    pub fn prepare() -> Result<()> {
        // Software composition can also open Vulkan for a dma-buf client.
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
            let mut again = Command::new(std::env::current_exe()?);
            again.args(std::env::args_os().skip(1));
            stilra_sys::own_env::override_in_exec(&mut again, "VK_LOADER_LAYERS_DISABLE", "*");
            return Err(again.exec());
        }

        Ok(())
    }

    /// Opens the renderer: the GPU, else lavapipe. Fails when lavapipe fails too:
    /// there is no other way to compose.
    pub fn open<C: RenderCanvas>(&self, backend: &str, size: (i32, i32)) -> Result<Renderer<C>> {
        let renderer = self.open_any(backend, size);
        C::Device::discard();
        renderer
    }

    fn open_any<C: RenderCanvas>(&self, backend: &str, size: (i32, i32)) -> Result<Renderer<C>> {
        if !matches!(backend, "headless" | "kms") {
            return Err(Error::other("unknown Vulkan output backend"));
        }

        if self.wants_gpu(backend) {
            match Self::open_vulkan(backend, size) {
                Ok(renderer) => return Ok(renderer),
                Err(error) => {
                    stilra_log::warn!(
                        "renderer",
                        "GPU Vulkan initialization failed: {error}; composing on lavapipe"
                    );
                    notice_lavapipe();
                }
            }
        } else {
            let reason = if *self == Self::Auto {
                "virtual output"
            } else {
                "software selected"
            };
            stilra_log::info!(
                "renderer",
                renderer = "lavapipe",
                backend = backend,
                "{reason}: composing on lavapipe"
            );

            if backend == "kms" {
                notice_lavapipe();
            }
        }

        Self::open_node(0, backend, size).map_err(no_renderer)
    }

    /// Opens lavapipe in place of a lost device.
    pub fn open_fallback<C: RenderCanvas>(size: (i32, i32)) -> Result<Renderer<C>> {
        #[cfg(feature = "testing")]
        if LAVAPIPE_ABSENT.load(Ordering::Relaxed) {
            return Err(Error::other("no lavapipe (test)"));
        }

        Self::open_node(0, "recovery", size)
    }

    /// Opens the GPU: `WM_VK_RENDER_NODE` (`0` is lavapipe), else the render node.
    pub fn open_vulkan<C: RenderCanvas>(backend: &str, size: (i32, i32)) -> Result<Renderer<C>> {
        Self::open_node(Self::gpu_node(backend)?, backend, size)
    }

    /// The GPU's node: `WM_VK_RENDER_NODE` (`0` is lavapipe), else the render node.
    pub(crate) fn gpu_node(backend: &str) -> Result<u64> {
        #[cfg(feature = "testing")]
        if gpu_absent() {
            return Err(Error::other("no GPU (test)"));
        }

        Ok(match std::env::var_os("WM_VK_RENDER_NODE") {
            Some(value) if value == "0" => 0, // lavapipe
            Some(path) => std::fs::metadata(path)?.rdev(),
            None if backend == "headless" => device_number()?,
            None => std::fs::metadata("/dev/dri/renderD128")?.rdev(),
        })
    }

    /// Whether the device enables the profiler's dependency probes.
    pub(crate) fn probes(backend: &str) -> bool {
        backend == "headless"
            && stilra_sys::test_string!("WM_TEST_GPU_PROFILE").as_deref() == Some("1")
    }

    pub fn open_node<C: RenderCanvas>(
        node: u64,
        backend: &str,
        size: (i32, i32),
    ) -> Result<Renderer<C>> {
        let probes = Self::probes(backend);
        let device = match C::Device::take(node) {
            Some(device) => device,
            None => C::Device::open_with_profile_wait(node, probes)?,
        };
        let device = Rc::new(device);
        let priority = device.global_priority();

        if priority.fell_back() {
            // Every device after the startup one (GPU reset, hotplug, VT switch) lands here.
            stilra_log::info!(
                "renderer",
                global_priority = priority.as_str(),
                backend = backend,
                "Vulkan queue falls back to the default priority"
            );
        }

        stilra_log::info!(
            "renderer",
            renderer = "vulkan",
            backend = backend,
            device = device.name(),
            driver = device.driver(),
            loader = device.loader(),
            global_priority = device.global_priority().as_str(),
            "Vulkan device selected"
        );
        stilra_trace::profile::phase_tagged("vk-global-priority", device.global_priority().tag());
        phase("vk-device");
        stilra_trace::profile::phase("vk-device");
        let observer =
            stilra_trace::profile::enabled().then_some(crate::profile_jobs::pipeline as fn(_));
        let graphics = C::pipelines(device, observer)?;
        phase("vk-pipelines");
        stilra_trace::profile::phase("vk-pipelines");
        let graphics = Rc::new(graphics);
        let canvas = C::new(graphics, size.0 as u32, size.1 as u32)?;
        phase("vk-canvas");

        let mut renderer = Renderer::new(canvas);

        if probes {
            renderer.profile_probe = std::env::var_os("XDG_RUNTIME_DIR")
                .map(std::path::PathBuf::from)
                .map(|runtime| runtime.join("profile-gpu-probe"));
        }

        Ok(renderer)
    }
}

/// The error when lavapipe, the last renderer, fails to open: the session cannot draw.
pub fn no_renderer(error: Error) -> Error {
    Error::other(format!(
        "no renderer: lavapipe (Mesa's software Vulkan driver) failed to open: {error}; \
         install Mesa's Vulkan drivers (lavapipe) \
         or add its lvp_icd manifest to VK_ADD_DRIVER_FILES"
    ))
}
