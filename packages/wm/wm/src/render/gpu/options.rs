use super::Renderer;
use std::io::{Error, Result};
use std::os::unix::{fs::MetadataExt, process::CommandExt};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, Ordering};
use stilra_sys::vk::{Canvas, Device, QuadPipelines};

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
pub(crate) const LAVAPIPE_NOTICE: &str = "No graphics card is available, so the screen is \
    drawn by the processor. Animations and video may be slow.";

/// Notice state: none, pending (the next frame shows it), shown.
static NOTICE: AtomicU8 = AtomicU8::new(0);
const NOTICE_PENDING: u8 = 1;
const NOTICE_SHOWN: u8 = 2;

/// The lavapipe notice is due: a display composes on lavapipe. Once per session.
pub(super) fn notice_lavapipe() {
    let _ = NOTICE.compare_exchange(0, NOTICE_PENDING, Ordering::Relaxed, Ordering::Relaxed);
}

/// Whether the lavapipe notice was shown this session.
#[cfg(feature = "testing")]
pub(crate) fn lavapipe_noticed() -> bool {
    NOTICE.load(Ordering::Relaxed) == NOTICE_SHOWN
}

impl crate::state::State {
    /// Shows the pending lavapipe notice on the banner (before a frame composes).
    pub(crate) fn show_renderer_notice(&mut self) {
        if NOTICE
            .compare_exchange(
                NOTICE_PENDING,
                NOTICE_SHOWN,
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .is_ok()
        {
            self.show_notice(LAVAPIPE_NOTICE);
        }
    }
}

impl Selection {
    /// Whether the GPU is tried first; lavapipe always composes otherwise. `auto`
    /// tries it on a real display (KMS), virtual outputs compose on lavapipe.
    fn wants_gpu(self, backend: &str) -> bool {
        self == Self::Vulkan || (self == Self::Auto && backend == "kms")
    }

    pub fn prepare() -> Result<()> {
        // Software composition can also open Vulkan for a dma-buf client.
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
            return Err(Command::new(std::env::current_exe()?)
                .args(std::env::args_os().skip(1))
                .env("VK_LOADER_LAYERS_DISABLE", "*")
                .exec());
        }

        Ok(())
    }

    /// Opens the renderer: the GPU, else lavapipe. `None` only when lavapipe fails
    /// too (the CPU composes then).
    pub fn open(&self, backend: &str, size: (i32, i32)) -> Result<Option<Renderer>> {
        if !matches!(backend, "headless" | "kms") {
            return Err(Error::other("unknown Vulkan output backend"));
        }

        if self.wants_gpu(backend) {
            match Self::open_vulkan(backend, size) {
                Ok(renderer) => return Ok(Some(renderer)),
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

        match Self::open_node(0, backend, size) {
            Ok(renderer) => Ok(Some(renderer)),
            Err(error) => {
                stilra_log::error!(
                    "renderer",
                    "lavapipe initialization failed: {error}; composing on the CPU"
                );
                Ok(None)
            }
        }
    }

    /// Opens the GPU: `WM_VK_RENDER_NODE` (`0` is lavapipe), else the render node.
    pub(super) fn open_vulkan(backend: &str, size: (i32, i32)) -> Result<Renderer> {
        #[cfg(feature = "testing")]
        if crate::testing::gpu_absent() {
            return Err(Error::other("no GPU (test)"));
        }

        let node = match std::env::var_os("WM_VK_RENDER_NODE") {
            Some(value) if value == "0" => 0, // lavapipe
            Some(path) => std::fs::metadata(path)?.rdev(),
            None if backend == "headless" => crate::handlers::linux_dmabuf::device_number()?,
            None => std::fs::metadata("/dev/dri/renderD128")?.rdev(),
        };

        Self::open_node(node, backend, size)
    }

    pub(super) fn open_node(node: u64, backend: &str, size: (i32, i32)) -> Result<Renderer> {
        let probes =
            backend == "headless" && std::env::var("WM_TEST_GPU_PROFILE").as_deref() == Ok("1");
        let device = Rc::new(Device::open_with_profile_wait(node, probes)?);
        stilra_log::info!(
            "renderer",
            renderer = "vulkan",
            backend = backend,
            device = device.name(),
            driver = device.driver(),
            loader = device.loader(),
            "Vulkan device selected"
        );
        crate::diagnostics::phase("vk-device");
        let graphics = if std::env::var("STILRA_PROFILE_GPU").as_deref() == Ok("1")
            && stilra_trace::profile::enabled()
        {
            stilra_sys::vk::profile_pipelines(0, super::profile_jobs::pipeline, || {
                QuadPipelines::new(device)
            })?
        } else {
            QuadPipelines::new(device)?
        };
        crate::diagnostics::phase("vk-pipelines");
        let graphics = Rc::new(graphics);
        let canvas = Canvas::new(graphics, size.0 as u32, size.1 as u32)?;
        crate::diagnostics::phase("vk-canvas");

        let mut renderer = Renderer::new(canvas);

        if probes {
            renderer.profile_probe = std::env::var_os("XDG_RUNTIME_DIR")
                .map(std::path::PathBuf::from)
                .map(|runtime| runtime.join("profile-gpu-probe"));
        }

        Ok(renderer)
    }
}

/// Whether a test pinned composition to the CPU path, to compare it with Vulkan.
pub(crate) fn cpu_pinned() -> bool {
    #[cfg(feature = "testing")]
    return crate::testing::cpu_compose();

    #[cfg(not(feature = "testing"))]
    false
}
