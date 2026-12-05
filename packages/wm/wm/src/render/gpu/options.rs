use super::Renderer;
use std::io::{Error, Result};
use std::os::unix::{fs::MetadataExt, process::CommandExt};
use std::process::Command;
use std::rc::Rc;
use stilra_sys::vk::{Canvas, Device, QuadPipelines};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    #[default]
    Software,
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
    pub fn prepare() -> Result<()> {
        // Software composition also opens Vulkan when a client submits a GPU dma-buf.
        if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
            return Err(Command::new(std::env::current_exe()?)
                .args(std::env::args_os().skip(1))
                .env("VK_LOADER_LAYERS_DISABLE", "*")
                .exec());
        }

        Ok(())
    }

    pub fn open(&self, backend: &str, size: (i32, i32)) -> Result<Option<Renderer>> {
        // ADR 0003 keeps automatic selection on software until every benchmark wins.
        if *self != Self::Vulkan {
            let reason = match self {
                Self::Auto => "auto policy requires Vulkan to win all benchmark rows",
                _ => "software selected",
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

        let node = match std::env::var_os("WM_VK_RENDER_NODE") {
            Some(value) if value == "0" => 0, // lavapipe
            Some(path) => std::fs::metadata(path)?.rdev(),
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

        Ok(Some(Renderer::new(canvas)))
    }
}
