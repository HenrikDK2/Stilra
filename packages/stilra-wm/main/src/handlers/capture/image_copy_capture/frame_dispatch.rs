//! `ext_image_copy_capture_frame_v1` request handling and buffer-local damage mapping.

use crate::handlers::{desktop::panel::capture::PanelCaptureState as _, *};
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::{
    self as frame, ExtImageCopyCaptureFrameV1,
};
use wm_capture::frame::{FrameData, fail_frame};
use wm_capture_model::session::Session;
use wm_core::layout::Rect;

/// Clip a client's buffer-local `damage_buffer` rectangle against the buffer's
/// dimensions `(0, 0, crop.w, crop.h)` and translate it into canvas coordinates.
pub(crate) fn clip_buffer_damage(crop: Rect, x: i32, y: i32, width: i32, height: i32) -> Rect {
    let local = Rect::new(x, y, width, height).clip(Rect::new(0, 0, crop.w, crop.h));
    if local.is_empty() {
        return Rect::default();
    }

    Rect::new(crop.x + local.x, crop.y + local.y, local.w, local.h)
}

use crate::user_data::Data;

impl Dispatch<ExtImageCopyCaptureFrameV1, Data<FrameData>> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &ExtImageCopyCaptureFrameV1,
        request: frame::Request,
        data: &Data<FrameData>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let mut session = state.capture.session_mut(data.session);
        let Some(frame) = session
            .as_deref_mut()
            .and_then(|session| session.frame.as_mut())
            .filter(|frame| frame.object.is_ext(object))
        else {
            // Finished frames, and frames of stopped sessions, are not held by a session.
            if matches!(request, frame::Request::Capture) {
                if data.mark_captured() {
                    object.post_error(frame::Error::AlreadyCaptured, "frame already captured");
                } else {
                    fail_frame(object, data, frame::FailureReason::Stopped);
                }
            }

            return;
        };

        if frame.captured && !matches!(request, frame::Request::Destroy) {
            object.post_error(frame::Error::AlreadyCaptured, "frame already captured");
            return;
        }

        match request {
            frame::Request::AttachBuffer { buffer } => frame.buffer = Some(buffer),
            frame::Request::DamageBuffer {
                x,
                y,
                width,
                height,
            } => {
                if x < 0 || y < 0 || width <= 0 || height <= 0 {
                    object.post_error(frame::Error::InvalidBufferDamage, "invalid damage");
                    return;
                }

                let mapped = clip_buffer_damage(frame.crop, x, y, width, height);
                if !mapped.is_empty() {
                    frame.damage.add(mapped);
                }
            }
            frame::Request::Capture => {
                if frame.buffer.is_none() {
                    object.post_error(frame::Error::NoBuffer, "no buffer attached");
                    return;
                }

                frame.captured = true;
                data.mark_captured();

                if session.is_some_and(Session::continue_sharing) {
                    state.panel_session_started(data.session);
                }
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &ExtImageCopyCaptureFrameV1,
        data: &Data<FrameData>,
    ) {
        let Some(session) = state.capture.session_mut(data.session) else {
            return;
        };

        if session
            .frame
            .as_ref()
            .is_some_and(|f| f.object.is_ext(object))
        {
            session.frame = None;
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn damage_buffer_clips_in_buffer_local_space_then_translates_by_crop_origin() {
        let crop = Rect::new(1920, 100, 800, 600);

        // Buffer-local rect inside secondary monitor crop translates to canvas coordinates.
        assert_eq!(
            clip_buffer_damage(crop, 10, 20, 50, 40),
            Rect::new(1930, 120, 50, 40)
        );

        // Oversized buffer-local rect clips to buffer dimensions without overflowing i32.
        assert_eq!(
            clip_buffer_damage(crop, 790, 590, i32::MAX, i32::MAX),
            Rect::new(2710, 690, 10, 10)
        );

        // Buffer-local rect entirely outside buffer dimensions yields empty damage.
        assert!(clip_buffer_damage(crop, 800, 0, 50, 50).is_empty());
    }
}
