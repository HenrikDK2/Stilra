//! Headless Vulkan renderers for pixel tests; `None` where there is no device.
use std::io;
use wm_gpu::options::Selection;
use wm_state::GpuRenderer as Renderer;

pub fn renderer(size: (i32, i32)) -> Option<Renderer> {
    renderer_with_selection(Selection::Vulkan, size)
}

pub fn renderer_with_selection(selection: Selection, size: (i32, i32)) -> Option<Renderer> {
    optional(selection.open("headless", size))
        .expect("initialize Vulkan for pixel test")
        .map(Renderer::new)
}

fn optional<T>(opened: io::Result<T>) -> io::Result<Option<T>> {
    match opened {
        Ok(renderer) => Ok(Some(renderer)),
        Err(error) => {
            let reason = error.to_string();
            if reason.contains("no matching Vulkan 1.2 device")
                || reason.contains("could not load libvulkan.so.1")
                || reason.contains("vkCreateInstance: VkResult -9")
            {
                eprintln!("skipped: {error}");
                Ok(None)
            } else {
                Err(error)
            }
        }
    }
}

#[cfg(test)]
#[test]
fn hdr_fixture_surfaces_an_initialization_failure() {
    let renderer = optional::<()>(Err(io::Error::other(
        "vkCreateComputePipelines: VkResult -3",
    )));
    assert_eq!(
        renderer.unwrap_err().to_string(),
        "vkCreateComputePipelines: VkResult -3",
    );
    assert_eq!(optional(Ok(7)).unwrap(), Some(7));
}
