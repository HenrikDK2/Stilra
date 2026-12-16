//! Present AB24 pixels from a system-memory or Vulkan DMA-BUF.

use super::*;
use std::rc::Rc;
use stilra_sys_vulkan::vk::{Device, Format, external::producer::Content};

const SIZE: (u32, u32) = (320, 240);
const AB24: [u8; 4] = *b"AB24";

pub(super) fn exercise(
    mode: &str,
    client: &mut Client,
    queue: &mut wayland_client::EventQueue<Client>,
    manager: &manager::ZwpLinuxDmabufV1,
) -> Result<()> {
    let handle = &queue.handle();
    let (width, height) = SIZE;

    let buffer = if mode == "dma-gpu-rgba" {
        let render_node = std::env::var_os("WM_VK_RENDER_NODE").ok_or("missing render node")?;
        let node = std::fs::metadata(render_node)?.rdev();
        let device = Rc::new(Device::open(node)?);
        let modifier = device
            .copy_modifiers(Format::AB24)?
            .into_iter()
            .filter(|modifier| modifier.exportable)
            .max_by_key(|modifier| modifier.planes);

        let Some(modifier) = modifier else {
            println!("gpu skip");
            return Ok(());
        };

        let (buffer, _) = gpu::export(
            &device,
            (&AB24, modifier),
            manager,
            handle,
            SIZE,
            Content::Solid([1., 0., 0., 1.]),
        )?;
        println!("gpu planes {}", modifier.planes);
        buffer
    } else {
        let pixels = (width * height) as usize;
        let bytes = pixels * 4;
        let (mut backing, mem) = OutputMemory::wayland_pool(bytes)?;
        backing.copy(0, &[0, 0, 255, 255].repeat(pixels))?;
        let fd = Udmabuf::open()?.create(mem.as_fd(), 0, bytes as u64)?;
        let params = manager.create_params(handle, ());
        params.add(fd.as_fd(), 0, 0, width * 4, 0, 0);
        let buffer = params.create_immed(
            width as i32,
            height as i32,
            u32::from_le_bytes(AB24),
            params::Flags::empty(),
            handle,
            (),
        );
        params.destroy();
        buffer
    };

    client.surface.attach(Some(&buffer), 0, 0);
    client.surface.damage(0, 0, width as i32, height as i32);
    client.surface.commit();
    queue.roundtrip(client)?;
    std::io::stdin().read_exact(&mut [0])?;
    Ok(())
}
