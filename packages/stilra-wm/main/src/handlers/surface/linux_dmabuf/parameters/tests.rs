//! Mapped images stay a direct-present lease.
use super::Image;
use crate::render::direct::DirectState;
use crate::state::access::AccessState as _;

#[stilra_unit::test]
fn mapped_rgba_images_can_be_retained_for_direct_present() {
    use crate::state::State;
    use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
    use wm_buffer::staged::Update;

    let (display, mut state, _connection) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let bounds = state.bounds();
    state.surfaces[1].regions.opaque.add(bounds);
    state.direct.cpu_dmabuf = true;

    for format in [*b"XB24", *b"AB24"] {
        let mut image = Image::unmapped_for_test();
        image.format = format;
        image.width = bounds.w;
        image.height = bounds.h;
        image.stride = bounds.w as usize * 4;
        let size = image.stride * bounds.h as usize;
        image.fd.set_len(size as u64).unwrap();
        image.map = Some(stilra_sys::memory::Mapping::new(&image.fd, size).unwrap());
        let buffer = client
            .create_resource::<WlBuffer, _, State>(&display.handle(), 1, image)
            .unwrap();
        state.surfaces[1].staged.buffer = Update::Set(buffer);
        assert!(state.retain_candidate(1));
    }
}
