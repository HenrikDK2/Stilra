//! Lives in `wm_capture_ops::window::intake`; its tests need the whole compositor.
#[cfg(feature = "unit-tests")]
pub(crate) use wm_capture_ops::window::intake::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use crate::{
        capture::{
            CaptureLifecycle as _, ComposeWindow as _, Content, Session, StopReason,
            WindowIntake as _, window::Window,
        },
        commit::viewport::Swapped,
        scale::Scale,
        state::PixelStorage,
    };
    use wm_core::layout::Rect;
    use wm_ops_base::pixels::PhysicalPixels as _;

    #[stilra_unit::test]
    fn last_window_capture_releases_the_native_scaled_reader_copy() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let surface = &mut state.surfaces[1];
        surface.mapped = true;
        surface.image.alpha = false;
        let key = (surface.id, surface.map_generation);
        let native = (1600, 1000);
        surface.scaling.current.buffer_scale = 2;
        surface.scale = Scale::from_120(138);
        let placement = surface
            .scaling
            .current
            .place(native, surface.scale)
            .unwrap();
        let (width, height) = placement.physical;
        assert_eq!((width, height), (920, 575));
        (surface.image.w, surface.image.h) = (width, height);
        surface.scaling.placement = Some(placement);
        surface.scaling.gpu_pixels = Some(Default::default());
        let mut pixels = PixelStorage::new((native.0 * native.1 * 4) as usize);
        for (index, byte) in pixels.iter_mut().enumerate() {
            *byte = (index ^ (index >> 8)) as u8;
        }
        surface.scaling.other = Some(Box::new(Swapped {
            pixels,
            width: native.0,
            height: native.1,
        }));

        for id in [1, 2] {
            let mut session = Session::new(id, None, Content::Output { cursor: false });
            session.window = Some(Box::new(Window::new(key, Rect::new(0, 0, width, height))));
            state.capture.sessions.push(session);
        }
        state.mark_captured();
        let window = state.capture.sessions[0].window.as_deref_mut().unwrap();
        let tree = window.members(&state.surfaces, 1);
        let image = window.prepare(&state.surfaces, &tree, 1, false);
        let pixels = image.pixels(&state.surfaces[1], window.staging()).pixels;
        let original = pixels.to_vec();
        assert_eq!(original.len(), 2_116_000);
        state.end_capture(1, StopReason::User);
        let surface = &state.surfaces[1];
        assert!(surface.captured);
        assert!(surface.scaling.gpu_pixels.as_ref().unwrap().get().is_some());

        state.end_capture(2, StopReason::User);
        let surface = &state.surfaces[1];
        assert!(!surface.captured);
        assert!(surface.scaling.gpu_pixels.as_ref().unwrap().get().is_none());
        assert!(&**surface.physical_pixels() == original.as_slice());
    }
}
