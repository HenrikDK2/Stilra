//! Registry/transport floor. Serves discovery, global binds and wl_display.sync only.
mod epoll;
#[cfg(feature="count-alloc")]
mod count;
use std::{os::fd::AsFd, sync::Arc};
use wayland_protocols::xdg::shell::server::xdg_wm_base::XdgWmBase;
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    Resource, protocol::{wl_compositor::WlCompositor, wl_shm::{Format, WlShm}},
};

struct State;
macro_rules! registry_global {
    ($ty:ty, $on_bind:expr) => {
        impl GlobalDispatch<$ty, ()> for State {
            fn bind(_: &mut State, _: &DisplayHandle, _: &Client, new: New<$ty>, _: &(), init: &mut DataInit<'_, State>) {
                ($on_bind)(init.init(new, ()));
            }
        }
        impl Dispatch<$ty, ()> for State {
            fn request(_: &mut State, _: &Client, obj: &$ty, _: <$ty as Resource>::Request, _: &(), _: &DisplayHandle, _: &mut DataInit<'_, State>) {
                obj.post_error(0u32, "measurement stub only supports registry discovery");
            }
        }
    };
}
registry_global!(WlCompositor, |_: WlCompositor| {});
registry_global!(XdgWmBase, |_: XdgWmBase| {});
registry_global!(WlShm, |shm: WlShm| {
    shm.format(Format::Argb8888);
    shm.format(Format::Xrgb8888);
});

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut display = Display::<State>::new()?;
    let listener = ListeningSocket::bind("wm-floor")?;
    let mut handle = display.handle();
    handle.create_global::<State, WlCompositor, _>(1, ());
    handle.create_global::<State, WlShm, _>(1, ());
    handle.create_global::<State, XdgWmBase, _>(1, ());
    let wait = epoll::WaitSet::new(&[listener.as_fd(), display.as_fd()])?;
    let mut state = State;
    loop {
        wait.wait()?;
        while let Some(stream) = listener.accept()? {
            handle.insert_client(stream, Arc::new(()))?;
        }
        display.dispatch_clients(&mut state)?;
        display.flush_clients()?;
        #[cfg(feature="count-alloc")]
        count::sample();
    }
}
