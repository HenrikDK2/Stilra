//! A surface with a dma-buf whose import can fail.
use std::{
    fs::File,
    os::{fd::AsRawFd, unix::fs::FileExt},
};
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::{Display, Resource};
use wm_buffer::dmabuf::Image;
use wm_core::layout::Rect;
use wm_core::pixels::PixelStorage;
use wm_state::State;

pub(crate) fn buffer(display: &Display<State>, state: &State) -> WlBuffer {
    state.surfaces[1]
        .obj
        .client()
        .unwrap()
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, Image::unmapped_for_test())
        .unwrap()
}

pub(crate) fn fixture() -> (Display<State>, State, WlBuffer, File, impl Sized) {
    let (display, mut state, client) = crate::backend::kms::tests::timing::cursor_state();
    let buffer = buffer(&display, &state);
    let surface = &mut state.surfaces[1];
    // The test owns a mapped application surface without starting Xwayland.
    surface.xwayland.role = true;
    surface.mapped = true;
    surface.image.w = 8;
    surface.image.h = 4;
    surface.image.pixels = PixelStorage::new(128);
    surface.rect = Some(Rect::new(0, 0, 8, 4));
    surface.dma.current = Some(buffer.clone());
    surface.dma.replace_placeholder(true);
    state
        .render
        .copier
        .prepare_with(|| Err(std::io::Error::other("injected copier refusal")))
        .unwrap_err();
    state.dirty.clear();
    let trace = stilra_sys::memory::anonymous_file().unwrap();
    state.trace = wm_trace_model::Trace::new(
        Some(format!("/proc/self/fd/{}", trace.as_raw_fd()).into()),
        128,
    )
    .unwrap();
    (display, state, buffer, trace, client)
}

pub(crate) fn lease_attempts(state: &State, trace: &File) -> usize {
    state.trace.write().unwrap();
    let mut bytes = vec![0; trace.metadata().unwrap().len() as usize];
    trace.read_exact_at(&mut bytes, 0).unwrap();
    String::from_utf8(bytes)
        .unwrap()
        .matches("dmabuf-lease-import")
        .count()
}
