use super::*;
mod feedback;
mod gpu;
mod misuse;
mod rgba;
mod syncobj;
mod window;
mod yuv;
use std::{
    fs::File,
    os::{
        fd::{BorrowedFd, OwnedFd},
        unix::fs::MetadataExt,
    },
};
use wayland_client::{Proxy, globals::GlobalList};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as manager,
};
use window::Window;

use stilra_sys::memory::OutputMemory;
use stilra_sys_dmabuf::dmabuf::{Access, Udmabuf, export_sync_file, import_sync_file};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const XR24: u32 = u32::from_le_bytes(*b"XR24");
const AR24: u32 = u32::from_le_bytes(*b"AR24");
const STRIDE: u32 = 320 * 4;
const SIZE: usize = 320 * 240 * 4;
delegate_noop!(Client: ignore manager::ZwpLinuxDmabufV1);
type Import = std::sync::OnceLock<std::result::Result<wl_buffer::WlBuffer, &'static str>>;
delegate_noop!(Client: ignore params::ZwpLinuxBufferParamsV1);

impl Dispatch<params::ZwpLinuxBufferParamsV1, Import> for Client {
    fn event(
        _: &mut Self,
        _: &params::ZwpLinuxBufferParamsV1,
        event: params::Event,
        import: &Import,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        import_reply(import, event);
    }

    wayland_client::event_created_child!(Client,params::ZwpLinuxBufferParamsV1,[0=>(wl_buffer::WlBuffer,())]);
}

fn import_reply(import: &Import, event: params::Event) {
    let reply = match event {
        params::Event::Created { buffer } => Ok(buffer),
        params::Event::Failed => Err("import failed"),
        _ => return,
    };
    import.set(reply).expect("one reply per dma-buf import");
}

#[test]
fn rejected_import_cannot_reuse_another_requests_buffer() {
    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let buffer = wl_buffer::WlBuffer::inert(conn.backend().downgrade());
    let first = Import::new();
    let second = Import::new();
    import_reply(&first, params::Event::Created { buffer });
    assert!(second.get().is_none());
    import_reply(&second, params::Event::Failed);
    assert!(first.get().unwrap().is_ok());
    assert_eq!(
        second.get().unwrap().as_ref().unwrap_err(),
        &"import failed"
    );
}

fn device_number() -> std::io::Result<u64> {
    selected_node(std::env::var_os("WM_COPY_FLOW_NODE").as_deref(), || {
        std::fs::metadata("/dev/dri/renderD128").map(|m| m.rdev())
    })
}

fn selected_node(
    node: Option<&std::ffi::OsStr>,
    probe: impl FnOnce() -> std::io::Result<u64>,
) -> std::io::Result<u64> {
    if node == Some("0".as_ref()) {
        return Ok(0);
    }

    match probe() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        result => result,
    }
}

#[test]
fn only_zero_or_a_missing_render_node_selects_software() {
    assert_eq!(selected_node(Some("0".as_ref()), || panic!()).unwrap(), 0);
    assert_eq!(selected_node(Some("1".as_ref()), || Ok(123)).unwrap(), 123);
    assert_eq!(
        selected_node(None, || Err(std::io::ErrorKind::NotFound.into())).unwrap(),
        0
    );
    assert!(selected_node(None, || Err(std::io::ErrorKind::PermissionDenied.into())).is_err());
}

pub(super) fn exercise(
    mode: &str,
    client: &mut Client,
    globals: &GlobalList,
    queue: &mut wayland_client::EventQueue<Client>,
    conn: &Connection,
    role: Option<&xdg_toplevel::XdgToplevel>,
) -> Result<()> {
    let q = &queue.handle();
    let manager: manager::ZwpLinuxDmabufV1 = globals.bind(q, 4..=4, ())?;

    if mode.starts_with("dma-syncobj") {
        let context = syncobj::Context {
            globals,
            manager: &manager,
            conn,
        };

        return syncobj::exercise(mode, client, queue, &context);
    }

    if matches!(mode, "dma-rgba" | "dma-gpu-rgba") {
        return rgba::exercise(mode, client, queue, &manager);
    }

    if mode.starts_with("dma-gpu") {
        return gpu::exercise(mode, client, &manager, queue, role);
    }

    if mode.starts_with("dma-yuv") {
        return yuv::exercise(mode, client, globals, queue, &manager);
    }

    if mode == "dma-feedback" {
        return feedback::exercise(client, &manager, queue);
    }

    let (backing, mem) = OutputMemory::wayland_pool(SIZE)?;

    if mode == "dma-bad-descriptor" {
        let params = manager.create_params(q, ());
        params.add(mem.as_fd(), 0, 0, STRIDE, 0, 0);
        params.create_immed(320, 240, XR24, params::Flags::empty(), q, ());
        assert!(queue.roundtrip(client).is_err());
        assert_eq!(conn.protocol_error().unwrap().code, 7);
        return Ok(());
    }

    let fd = Udmabuf::open()?.create(mem.as_fd(), 0, SIZE as u64)?;
    let params = manager.create_params(q, Import::new());

    if let Some(code) = misuse::provoke(mode, &params, fd.as_fd(), q)? {
        assert!(queue.roundtrip(client).is_err());
        let error = conn.protocol_error().unwrap();
        assert_eq!(
            (error.object_interface.as_str(), error.object_id, error.code),
            (
                "zwp_linux_buffer_params_v1",
                params.id().protocol_id(),
                code
            )
        );
        return Ok(());
    }

    let mut window = Window {
        mode,
        client,
        queue,
        manager: &manager,
    };
    window.show_first(&params, backing, fd.as_fd(), role)?;

    if mode == "dma-disconnect" {
        return window.wait_with_live_params(fd.as_fd());
    }

    std::io::stdin().read_exact(&mut [0])?;
    let (params, replacement, next) = window.replace()?;
    std::io::stdin().read_exact(&mut [0])?;

    if mode == "dma-pixels" {
        window.switch_storage(globals, next.as_fd())?;
    }

    replacement.destroy();
    params.destroy();
    window.client.surface.attach(None, 0, 0);
    window.client.surface.commit();
    window.queue.roundtrip(window.client)?;
    Ok(())
}
