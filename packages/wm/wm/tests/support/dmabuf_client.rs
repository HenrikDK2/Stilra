use super::*;
#[path = "dmabuf_gpu_client.rs"]
mod gpu;
#[path = "dmabuf_syncobj_client.rs"]
mod syncobj;
#[path = "dmabuf_yuv_client.rs"]
mod yuv;
use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use wayland_client::{Proxy, globals::GlobalList};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_feedback_v1 as feedback,
    zwp_linux_dmabuf_v1 as manager,
};

use stilra_sys::{
    dmabuf::{Access, Udmabuf, export_sync_file, import_sync_file},
    memory::OutputMemory,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const XR24: u32 = u32::from_le_bytes(*b"XR24");
delegate_noop!(Client: ignore manager::ZwpLinuxDmabufV1);
impl Dispatch<params::ZwpLinuxBufferParamsV1, ()> for Client {
    fn event(
        s: &mut Self,
        _: &params::ZwpLinuxBufferParamsV1,
        e: params::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            params::Event::Created { buffer } => s.buffer = buffer,
            params::Event::Failed => eprintln!("import failed"),
            _ => {}
        }
    }
    wayland_client::event_created_child!(Client,params::ZwpLinuxBufferParamsV1,[0=>(wl_buffer::WlBuffer,())]);
}

impl Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        e: feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let device = std::fs::metadata("/dev/dri/renderD128")
            .map(|m| m.rdev())
            .unwrap_or_default()
            .to_ne_bytes();
        match e {
            feedback::Event::FormatTable { fd, size } => {
                assert_eq!(size, 128);
                let mut bytes = [0; 128];
                File::from(fd).read_exact_at(&mut bytes, 0).unwrap();

                for (entry, format) in bytes.as_chunks::<16>().0.iter().zip([
                    b"XR24", b"AR24", b"XR30", b"AR30", b"NV12", b"P010", b"YUYV", b"YU12",
                ]) {
                    assert_eq!(&entry[..4], &u32::from_le_bytes(*format).to_ne_bytes());
                    assert_eq!(&entry[8..], &[0; 8]);
                }

                eprintln!("table");
            }
            feedback::Event::MainDevice { device: d } => {
                assert_eq!(d, device);
                eprintln!("main");
            }
            feedback::Event::TrancheTargetDevice { device: d } => {
                assert_eq!(d, device);
                eprintln!("target");
            }
            feedback::Event::TrancheFormats { indices } => {
                assert_eq!(
                    indices,
                    (0..8u16).flat_map(u16::to_ne_bytes).collect::<Vec<_>>()
                );
                eprintln!("formats");
            }
            feedback::Event::TrancheDone => eprintln!("tranche"),
            feedback::Event::Done => eprintln!("done"),
            _ => {}
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "quality backlog: extract named steps"
)]
pub(super) fn exercise(
    mode: &str,
    s: &mut Client,
    g: &GlobalList,
    queue: &mut wayland_client::EventQueue<Client>,
    conn: &Connection,
    role: Option<&xdg_toplevel::XdgToplevel>,
) -> Result<()> {
    let q = &queue.handle();
    let manager: manager::ZwpLinuxDmabufV1 = g.bind(q, 4..=4, ())?;

    if mode.starts_with("dma-syncobj") {
        let context = syncobj::Context {
            globals: g,
            manager: &manager,
            conn,
        };

        return syncobj::exercise(mode, s, queue, &context);
    }

    if mode.starts_with("dma-gpu") {
        return gpu::exercise(mode, s, &manager, queue, role);
    }

    if mode.starts_with("dma-yuv") {
        return yuv::exercise(mode, s, g, queue, &manager);
    }

    if mode == "dma-feedback" {
        let default = manager.get_default_feedback(q, ());
        let surface = manager.get_surface_feedback(&s.surface, q, ());
        queue.roundtrip(s)?;
        default.destroy();
        surface.destroy();
        return Ok(());
    }

    let size = 320 * 240 * 4;
    let (mut backing, mem) = OutputMemory::wayland_pool(size)?;

    if mode == "dma-bad-descriptor" {
        let params = manager.create_params(q, ());
        params.add(mem.as_fd(), 0, 0, 1280, 0, 0);
        params.create_immed(320, 240, XR24, params::Flags::empty(), q, ());
        assert!(queue.roundtrip(s).is_err());
        assert_eq!(conn.protocol_error().unwrap().code, 7);
        return Ok(());
    }

    let fd = Udmabuf::open()?.create(mem.as_fd(), 0, size as u64)?;
    let p = manager.create_params(q, ());
    let add = |idx, offset, stride, modifier| p.add(fd.as_fd(), idx, offset, stride, 0, modifier);
    let stride = 1280;
    let flags = params::Flags::empty();

    let error = match mode {
        "dma-index" => {
            add(4, 0, stride, 0);
            Some(1)
        }
        "dma-repeat" => {
            add(0, 0, stride, 0);
            add(0, 0, stride, 0);
            Some(2)
        }
        "dma-mod" => {
            add(0, 0, stride, 1);
            Some(4)
        }
        "dma-empty" => {
            p.create(1, 1, XR24, flags);
            Some(3)
        }
        "dma-extra" => {
            add(0, 0, stride, 0);
            add(1, 0, stride, 0);
            p.create(1, 1, XR24, flags);
            Some(3)
        }
        "dma-used" => {
            add(0, 0, stride, 0);
            p.create(1, 1, XR24, flags);
            add(0, 0, stride, 0);
            Some(0)
        }
        "dma-format" => {
            add(0, 0, stride, 0);
            p.create(1, 1, 0, flags);
            Some(4)
        }
        "dma-size" => {
            add(0, 0, stride, 0);
            p.create_immed(0, 1, XR24, flags, q, ());
            Some(5)
        }
        "dma-offset" => {
            add(0, u32::MAX, stride, 0);
            p.create(1, 1, XR24, flags);
            Some(6)
        }
        "dma-stride" => {
            add(0, 0, 3, 0);
            p.create(1, 1, XR24, flags);
            Some(6)
        }
        "dma-flags" => {
            add(0, 0, stride, 0);
            p.create(1, 1, XR24, params::Flags::from_bits_retain(8));
            Some(4)
        }
        "dma-pixels"
        | "dma-fence"
        | "dma-disconnect"
        | "dma-fullscreen"
        | "dma-fullscreen-fence" => None,
        _ => return Err("unknown dma test".into()),
    };

    if let Some(code) = error {
        assert!(queue.roundtrip(s).is_err());
        let error = conn.protocol_error().unwrap();
        assert_eq!(
            (error.object_interface.as_str(), error.object_id, error.code),
            ("zwp_linux_buffer_params_v1", p.id().protocol_id(), code)
        );
        return Ok(());
    }

    let pixels = (0..size / 4)
        .flat_map(|i| [i as u8, (i / 320) as u8, 95, 255])
        .collect::<Vec<_>>();
    backing.copy(0, &pixels)?;
    let acquire = export_sync_file(fd.as_fd(), Access::Read)?;
    import_sync_file(fd.as_fd(), Access::Write, acquire.as_fd())?;

    if mode == "dma-fence" {
        import_sync_file(fd.as_fd(), Access::Write, std::io::stdout().as_fd())?;
    }

    if mode == "dma-fullscreen" || mode == "dma-fullscreen-fence" {
        // An output-sized opaque dma-buf on a fullscreen window can be presented directly.
        role.ok_or("dma-fullscreen needs a toplevel")?
            .set_fullscreen(None);
        queue.roundtrip(s)?;
    }

    add(0, 0, stride, 0);
    p.create(320, 240, XR24, flags);
    queue.roundtrip(s)?;
    p.destroy();
    s.surface.attach(Some(&s.buffer), 0, 0);
    s.surface.damage(0, 0, 320, 240);
    s.surface.frame(q, ());
    s.done = false;
    s.surface.commit();
    queue.roundtrip(s)?;
    eprintln!("dma commit");

    while !s.done {
        queue.blocking_dispatch(s)?;
    }

    eprintln!("dma frame");

    if mode == "dma-disconnect" {
        // Leave both live params and a committed buffer for disconnect cleanup.
        let abandoned = manager.create_params(q, ());
        abandoned.add(fd.as_fd(), 0, 0, stride, 0, 0);
        queue.roundtrip(s)?;
        eprintln!("dma live");
        std::io::stdin().read_exact(&mut [0])?;
        return Ok(());
    }

    let mut go = [0];
    std::io::stdin().read_exact(&mut go)?;
    let second = manager.create_params(q, ());
    let (mut second_backing, second_mem) = OutputMemory::wayland_pool(size)?;
    let next_fd = Udmabuf::open()?.create(second_mem.as_fd(), 0, size as u64)?;
    second.add(next_fd.as_fd(), 0, 0, stride, 0, 0);
    let replacement = second.create_immed(320, 240, XR24, flags, q, ());
    second_backing.copy(1280 * 10 + 40, &[21, 22, 23, 255])?;
    let fenced = mode == "dma-fullscreen-fence";

    if fenced {
        // The replacement's acquire fence stays pending until the flow signals it.
        import_sync_file(next_fd.as_fd(), Access::Write, std::io::stdout().as_fd())?;
        s.surface.frame(q, ());
        s.done = false;
    }

    s.surface.attach(Some(&replacement), 0, 0);
    s.surface.damage(10, 10, 1, 1);
    s.surface.commit();
    queue.roundtrip(s)?;

    while fenced && !s.done {
        queue.blocking_dispatch(s)?;
    }

    eprintln!("dma replaced");
    std::io::stdin().read_exact(&mut go)?;

    if mode == "dma-pixels" {
        // Switch storage types without changing ARGB format or dimensions.
        let alpha_params = manager.create_params(q, ());
        alpha_params.add(next_fd.as_fd(), 0, 0, stride, 0, 0);
        let alpha_dma =
            alpha_params.create_immed(320, 240, u32::from_le_bytes(*b"AR24"), flags, q, ());
        s.surface.attach(Some(&alpha_dma), 0, 0);
        s.surface.damage(0, 0, 320, 240);
        s.surface.commit();
        queue.roundtrip(s)?;

        let shm: wl_shm::WlShm = g.bind(q, 1..=1, ())?;
        let (mut shm_pixels, shm_file) = OutputMemory::wayland_pool(size)?;
        shm_pixels.copy(20 * stride as usize, [[1, 2, 3, 255]; 320].as_flattened())?;
        let pool = shm.create_pool(shm_file.as_fd(), size as i32, q, ());
        let alpha_shm =
            pool.create_buffer(0, 320, 240, stride as i32, wl_shm::Format::Argb8888, q, ());
        // Establish a uniform row, then partially replace it using import scratch.
        for width in [320, 1] {
            s.surface.attach(Some(&alpha_shm), 0, 0);
            s.surface.damage(0, 20, width, 1);
            s.surface.commit();
            queue.roundtrip(s)?;
        }

        eprintln!("shm patch shown");
        std::io::stdin().read_exact(&mut go)?;
    }

    replacement.destroy();
    second.destroy();
    s.surface.attach(None, 0, 0);
    s.surface.commit();
    queue.roundtrip(s)?;
    Ok(())
}
