//! The presentation times a client receives for successive frames.
use super::*;
use std::io::Read;
use stilra_sys::time::monotonic_ns;
use wm_capture_proto::Data;

/// `ext_image_copy_capture_frame_v1.presentation_time`: its event number and message size.
const TIME: (u32, u32) = (2, 20);

impl LockedCapture {
    /// Capture into the same buffer once more.
    fn capture_again(&mut self) {
        let session = &mut self.state.capture.sessions[0];
        let object = self
            ._client
            .create_resource::<ExtImageCopyCaptureFrameV1, _, State>(
                &self._display.handle(),
                1,
                Data(FrameData::new(session.id)),
            )
            .unwrap();
        let crop = Rect::new(0, 0, self.state.w, self.state.h);
        let mut frame = Frame::new(wm::testing::internals::capture::ext_frame(object), crop);
        frame.buffer = Some(self.buffer.clone());
        frame.captured = true;
        frame.wait_for_damage = false;
        session.frame = Some(frame);
        self.deliver();
    }

    /// The times sent since the last call, read from the client's socket.
    fn times(&mut self) -> Vec<u64> {
        self._display.flush_clients().unwrap();
        let peer = &mut self._peers[1];
        peer.set_nonblocking(true).unwrap();
        let mut bytes = vec![0; 65536];
        let len = peer.read(&mut bytes).unwrap();
        let words: Vec<u32> = bytes[..len]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_ne_bytes(*word))
            .collect();

        let mut rest = &words[..];
        let mut times = Vec::new();
        while let [_, header, ..] = *rest {
            let (message, next) = rest.split_at(header as usize >> 18);
            if (header & 0xffff, header >> 16) == TIME {
                let seconds = u64::from(message[2]) << 32 | u64::from(message[3]);
                times.push(seconds * 1_000_000_000 + u64::from(message[4]));
            }
            rest = next;
        }
        times
    }
}

/// Recorders drop or refuse a frame that is no newer than the one before it.
#[stilra_unit::test]
fn frames_for_one_refresh_report_rising_times() {
    // With covered content the main thread copies, else the worker.
    for covered in [false, true] {
        let mut case = LockedCapture::new(false);
        case.state.capture.sessions[0].content = Content::Output { cursor: true };
        if covered {
            let covered = wm_capture::overlay::Covered {
                rect: Rect::new(0, 0, 4, 4),
                mode: wm_core::config::ExcludeMode::Mask,
            };
            case.state.capture.exclude.layout.covered.push(covered);
        }

        let refresh = monotonic_ns() + 60_000_000_000;
        case.state.capture.times.aims_for(refresh);
        case.state.capture.times.composed();
        case.deliver();
        assert_eq!(case.times(), [refresh]);

        // Only the pointer moves before that refresh.
        case.state.pointer.hover.position = (16., 16.);
        case.capture_again();
        assert_eq!(case.times(), [refresh + 1]);

        // A second composed frame aims for the same refresh.
        case.state.capture.times.aims_for(refresh);
        case.state.capture.times.composed();
        case.capture_again();
        assert_eq!(case.times(), [refresh + 2]);

        // The next refresh is reported as it is.
        case.state.capture.times.aims_for(refresh + 8_000_000);
        case.state.capture.times.composed();
        case.capture_again();
        assert_eq!(case.times(), [refresh + 8_000_000]);
    }
}
