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

        if !matches!(backend, "headless" | "kms" | "nested") {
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

        let device = Rc::new(Device::open(node)?);
        stilra_log::info!(
            "renderer",
            renderer = "vulkan",
            backend = backend,
            device = device.name(),
            driver = device.driver(),
            "Vulkan device selected"
        );
        let graphics = Rc::new(QuadPipelines::new(device)?);
        let canvas = Canvas::new(graphics, size.0 as u32, size.1 as u32)?;

        Ok(Renderer::new(canvas))
    }
}

#[cfg(test)]
mod tests {
    use super::Selection;

    #[test]
    fn renderer_policy() {
        for backend in ["kms", "headless", "nested"] {
            assert_eq!(Selection::default().wants_vulkan(backend), backend == "kms");
            assert!(!Selection::Software.wants_vulkan(backend));
            assert!(Selection::Vulkan.wants_vulkan(backend));
        }
    }
}
