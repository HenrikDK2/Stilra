//! `proto-icon`: sets a named 32 px icon on a toplevel, removes it, then
//! changes the used icon and expects `immutable`; `proto-icon-retire` destroys
//! the toplevel while it still owns the icon.
use super::protocols_client::{Probe, map_window};
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::xdg::toplevel_icon::v1::client::{
    xdg_toplevel_icon_manager_v1 as manager, xdg_toplevel_icon_v1 as icon,
};

type Queue = wayland_client::EventQueue<Probe>;
type Error = Box<dyn std::error::Error>;

/// The executable ELF prefix of the AppImage fixture launches real foot after the gate opens.
pub(super) fn appimage_runtime() -> Result<(), Error> {
    use std::os::unix::{ffi::OsStrExt, net::UnixStream, process::CommandExt};

    let mut args = std::env::args_os();
    let program = args.next().ok_or("AppImage fixture needs an executable")?;
    let executable = std::path::PathBuf::from(args.next().unwrap_or(program));
    let app_id = executable
        .file_name()
        .ok_or("AppImage fixture needs a file name")?;
    let folder = executable
        .parent()
        .ok_or("AppImage fixture needs a parent")?;
    let gate = folder.with_file_name("appimage-map.sock");
    let mut connection = UnixStream::connect(gate)?;
    let mut release = Vec::new();
    connection.read_to_end(&mut release)?;

    if let Some(window_id) = release.strip_prefix(b"1") {
        let window_id = if window_id.is_empty() {
            app_id
        } else {
            std::ffi::OsStr::from_bytes(window_id)
        };

        return Err(std::process::Command::new("foot")
            .arg("-a")
            .arg(window_id)
            .exec()
            .into());
    }

    Ok(())
}

pub(super) fn dock(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
    advertise: bool,
) -> Result<(), Error> {
    let (_surface, toplevel, _file) = map_window(globals, queue, probe)?;

    if advertise {
        let q = &queue.handle();
        let icons: manager::XdgToplevelIconManagerV1 = globals.bind(q, 1..=1, ())?;
        let (buffer, _pixels) =
            harness::solid_buffer(globals, q, 32, 32, wl_shm::Format::Argb8888, 0xffe6_29a5)?;
        let icon = icons.create_icon(q, ());
        icon.add_buffer(&buffer, 1);
        icons.set_icon(&toplevel, Some(&icon));
        icon.destroy();
    }

    loop {
        queue.blocking_dispatch(probe)?;
    }
}

pub(super) fn run(
    conn: &Connection,
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
    retire: bool,
) -> Result<(), Error> {
    let q = &queue.handle();
    let icons: manager::XdgToplevelIconManagerV1 = globals.bind(q, 1..=1, ())?;
    let (_surface, toplevel, _file) = map_window(globals, queue, probe)?;
    eprintln!("icon sizes {:?}", probe.icon_sizes);

    let format = wl_shm::Format::Argb8888;
    let (buffer, _pixels) = harness::solid_buffer(globals, q, 32, 32, format, 0xff20_4060)?;
    let object = icons.create_icon(q, ());
    object.set_name("utilities-terminal".into());
    object.add_buffer(&buffer, 1);
    icons.set_icon(&toplevel, Some(&object));

    if retire {
        toplevel.destroy();
        queue.roundtrip(probe)?;

        return Ok(());
    }

    icons.set_icon(&toplevel, None);
    queue.roundtrip(probe)?;

    // A toplevel used the icon: it cannot change any more.
    object.add_buffer(&buffer, 2);
    assert!(queue.roundtrip(probe).is_err());

    let error = conn.protocol_error().ok_or("no protocol error")?;
    assert_eq!(error.code, icon::Error::Immutable as u32);

    Ok(())
}

impl Dispatch<manager::XdgToplevelIconManagerV1, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &manager::XdgToplevelIconManagerV1,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let manager::Event::IconSize { size } = event {
            probe.icon_sizes.push(size);
        }
    }
}

delegate_noop!(Probe: ignore icon::XdgToplevelIconV1);
