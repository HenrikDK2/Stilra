use super::Renderer;
use std::io::{Error, Result};
use std::os::unix::{fs::MetadataExt, process::CommandExt};
use std::process::Command;
use std::rc::Rc;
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

impl Selection {
    fn wants_vulkan(self, backend: &str) -> bool {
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

    pub fn open(&self, backend: &str, size: (i32, i32)) -> Result<Option<Renderer>> {
        if !self.wants_vulkan(backend) {
            let reason = if *self == Self::Auto {
                "automatic software selection for virtual output"
            } else {
                "software selected"
            };
            stilra_log::info!(
                "renderer",
                renderer = "software",
                backend = backend,
                "{reason}"
            );
            return Ok(None);
        }

        if !matches!(backend, "headless" | "kms") {
            return Err(Error::other("unknown Vulkan output backend"));
        }

        match Self::open_vulkan(backend, size) {
            Err(error) if *self == Self::Auto => {
                stilra_log::warn!(
                    "renderer",
                    "Vulkan initialization failed: {error}; using software"
                );
                Ok(None)
            }
            result => result.map(Some),
        }
    }

    pub(super) fn open_vulkan(backend: &str, size: (i32, i32)) -> Result<Renderer> {
        let node = match std::env::var_os("WM_VK_RENDER_NODE") {
            Some(value) if value == "0" => 0, // lavapipe
            Some(path) => std::fs::metadata(path)?.rdev(),
            None if backend == "headless" => crate::handlers::linux_dmabuf::device_number()?,
            None => std::fs::metadata("/dev/dri/renderD128")?.rdev(),
        };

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
pub(super) fn cpu_pinned() -> bool {
    #[cfg(feature = "testing")]
    return crate::testing::cpu_compose();

    #[cfg(not(feature = "testing"))]
    false
}
