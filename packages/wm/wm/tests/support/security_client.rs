//! `wp_security_context_v1` flow client: creates a sandbox listener, connects
//! to it and to the main socket, and prints what each connection can see.
//!
//! Prints `globals sandbox <names>` and `globals normal <names>` (sorted
//! interface names), then closes the listener and prints `listener closed`.
use super::*;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use wayland_client::globals::registry_queue_init;
use wayland_protocols::wp::security_context::v1::client::{
    wp_security_context_manager_v1 as manager, wp_security_context_v1 as context,
};

struct Idle;

delegate_noop!(Idle: ignore manager::WpSecurityContextManagerV1);
delegate_noop!(Idle: ignore context::WpSecurityContextV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Idle {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Sorted interface names a connection's registry offers.
fn interfaces(connection: &Connection) -> Result<String, Box<dyn std::error::Error>> {
    let (globals, _queue) = registry_queue_init::<Idle>(connection)?;
    let mut names: Vec<String> = globals
        .contents()
        .clone_list()
        .into_iter()
        .map(|global| global.interface)
        .collect();
    names.sort();

    Ok(names.join(" "))
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (connection, globals, mut queue) = harness::connect::<Idle>()?;
    let handle = &queue.handle();
    let manager = globals.bind::<manager::WpSecurityContextManagerV1, _, _>(handle, 1..=1, ())?;

    let runtime = std::env::var("XDG_RUNTIME_DIR")?;
    let path = std::path::Path::new(&runtime).join("sandbox-socket");
    let listener = UnixListener::bind(&path)?;
    let (close_here, close_for_wm) = UnixStream::pair()?;

    let context = manager.create_listener(listener.as_fd(), close_for_wm.as_fd(), handle, ());
    context.set_sandbox_engine("flow".into());
    context.set_app_id("org.flow.Sandbox".into());
    context.set_instance_id("one".into());
    context.commit();
    queue.roundtrip(&mut Idle)?;

    let sandboxed = Connection::from_socket(UnixStream::connect(&path)?)?;
    let restricted = interfaces(&sandboxed)?;
    let normal = interfaces(&connection)?;
    let power = "zwlr_output_power_manager_v1";
    assert!(!restricted.split_whitespace().any(|name| name == power));
    assert!(normal.split_whitespace().any(|name| name == power));
    eprintln!("globals sandbox {restricted}");
    eprintln!("globals normal {normal}");

    // The listener ends when the close fd hangs up.
    drop(close_here);
    drop(close_for_wm);
    queue.roundtrip(&mut Idle)?;
    eprintln!("listener closed");

    Ok(())
}
