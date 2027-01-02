//! A locked session shows no output, region or screencopy capture anything but black,
//! SDR or HDR, and never reads PQ pixels.
use std::{
    os::unix::{fs::FileExt, net::UnixStream},
    sync::Arc,
};
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::ExtImageCopyCaptureFrameV1;
use wayland_server::{Client, Display, Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::shm::Buffer;
use wm_capture::content::Content;
use wm_capture::frame::{Frame, FrameData};
use wm_capture_model::session::{Formats, Session};
use wm_capture_ops::flush::FlushCaptures as _;
use wm_capture_ops::jobs::CaptureJobsDone as _;
use wm_color_ops::output_color::Settings;
use wm_core::layout::Rect;
use wm_core::pixels::Pixels;
use wm_dispatch_base::output_cycle::size::frame_bytes;
use wm_scene::fill::FillState as _;
use wm_state::State;

pub(crate) mod freshness;
pub(crate) mod outputs;
pub(crate) mod reported;

/// Composed output pixels: the lock screen, or whatever lies under it.
const SHOWN: u8 = 0xA5;
/// What the client's buffer held before the capture.
const STALE: u8 = 0x5A;

struct LockedCapture {
    _display: Display<State>,
    state: State,
    buffer: WlBuffer,
    _client: Client,
    _peers: Vec<UnixStream>,
}

impl LockedCapture {
    /// One output session with a captured frame into an XRGB8888 or XRGB2101010 buffer.
    fn new(ten_bit: bool) -> Self {
        let (harness, peer) = wm::testing::PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        let mut handle = display.handle();
        let (server, client_peer) = UnixStream::pair().unwrap();
        let client = handle
            .insert_client(server, Arc::new(wm_window::spawn::PortalPeer))
            .unwrap();
        let (w, h) = (state.w, state.h);
        let len = frame_bytes(&state);
        state.frame.resize_for_full_overwrite(len);
        state.frame.fill(SHOWN);
        state.dirty.clear();

        let mut shm = Buffer::test_shm(&client, w, h);
        shm.ten_bit = ten_bit;
        shm.file.write_all_at(&vec![STALE; len], 0).unwrap();
        let buffer = client
            .create_resource::<WlBuffer, _, State>(&handle, 1, shm)
            .unwrap();

        let id = state.capture.allocate_id();
        let object = client
            .create_resource::<ExtImageCopyCaptureFrameV1, _, State>(
                &handle,
                1,
                wm_capture_proto::Data(FrameData::new(id)),
            )
            .unwrap();
        let mut frame = Frame::new(
            wm::testing::internals::capture::ext_frame(object),
            Rect::new(0, 0, w, h),
        );
        frame.buffer = Some(buffer.clone());
        frame.captured = true;
        let mut session = Session::new(id, None, Content::Output { cursor: false });
        session.frame = Some(frame);
        if ten_bit {
            session.formats = Formats::SdrAndHdr;
        }
        state.capture.sessions.push(session);

        Self {
            _display: display,
            state,
            buffer,
            _client: client,
            _peers: vec![peer, client_peer],
        }
    }

    fn lock(&mut self) {
        self.state.session.lock.set_locked(true);
        self.state.capture_lock_changed();
    }

    /// Flush, then let the capture worker land the copy.
    fn deliver(&mut self) {
        self.state.flush_capture();

        for _ in 0..200 {
            self.state.capture_fence_ready();
            let session = &self.state.capture.sessions[0];
            if session.frame.is_none() && session.copying.is_none() {
                return;
            }
            self.state.sync.poll.wait_timeout(10).unwrap();
        }

        panic!("the capture never completed");
    }

    fn delivered(&self) -> u64 {
        self.state.capture.sessions.first().map_or(0, |s| s.seq)
    }

    fn pixels(&self) -> Vec<u8> {
        let shm = self.buffer.data::<Buffer>().unwrap();
        let mut bytes = vec![0; shm.stride * shm.h as usize];
        shm.file.read_exact_at(&mut bytes, 0).unwrap();
        bytes
    }
}

#[stilra_unit::test]
fn locked_output_capture_delivers_black_instead_of_the_screen() {
    let mut case = LockedCapture::new(false);
    case.lock();
    case.deliver();

    assert_eq!(case.delivered(), 1, "the frame is delivered, not failed");
    let pixels = case.pixels();
    assert!(
        !pixels.contains(&SHOWN),
        "composed pixels leaked into a locked capture"
    );
    assert!(pixels.iter().all(|&byte| byte == 0), "every pixel is black");
}

#[stilra_unit::test]
fn locked_hdr_capture_reads_no_pq_pixels_and_delivers_black() {
    let mut case = LockedCapture::new(true);
    let words = vec![0x3FF0_0FFC_u32; frame_bytes(&case.state) / 4];
    let settings = Settings {
        white: Some(203),
        frame_average: None,
        peak: Some(1000.),
        min: None,
        edid_primaries: None,
        tuning: Default::default(),
        monitor: Default::default(),
    };
    wm_color_ops::output_color::start_with_target(
        &mut case.state,
        settings,
        Pixels::Memory(words.into()),
    );
    case.state.dirty.clear();
    assert!(case.state.capture.sessions[0].wants_hdr());
    case.lock();
    case.deliver();

    assert!(
        case.state.capture.hdr_bytes.is_empty(),
        "PQ pixels were read back while locked"
    );
    assert_eq!(
        case.delivered(),
        1,
        "a 10-bit buffer gets black, not a failure"
    );
    assert!(case.pixels().iter().all(|&byte| byte == 0));
}

#[stilra_unit::test]
fn lock_repaints_every_pixel_of_buffers_already_captured() {
    let mut case = LockedCapture::new(false);
    case.deliver();
    assert!(case.pixels().iter().all(|&byte| byte == SHOWN));

    // The next frame waits for damage; the screen itself has none.
    let id = case.state.capture.sessions[0].id;
    let handle = case._display.handle();
    let object = case
        ._client
        .create_resource::<ExtImageCopyCaptureFrameV1, _, State>(
            &handle,
            1,
            wm_capture_proto::Data(FrameData::new(id)),
        )
        .unwrap();
    let crop = Rect::new(0, 0, case.state.w, case.state.h);
    let mut frame = Frame::new(wm::testing::internals::capture::ext_frame(object), crop);
    frame.buffer = Some(case.buffer.clone());
    frame.captured = true;
    frame.wait_for_damage = true;
    // The client reports no damage to the buffer it already holds.
    frame.damage.clear();
    case.state.capture.sessions[0].frame = Some(frame);
    case.lock();
    case.deliver();

    assert_eq!(case.delivered(), 2);
    assert!(
        case.pixels().iter().all(|&byte| byte == 0),
        "pre-lock content must not survive in the buffer"
    );
}

#[stilra_unit::test]
fn paint_cursors_over_excluded_rect_never_leaks_cleartext_pixels() {
    let mut case = LockedCapture::new(false);
    let mask = case.state.desktop_pixel();
    assert!(
        !mask.contains(&SHOWN),
        "test sentinel must differ from desktop mask color"
    );

    case.state
        .pointer
        .cursor
        .show_client(wm_input::cursor_theme::Image {
            width: 4,
            height: 4,
            hotspot: (0, 0),
            pixels: [0x0000_0000, 0x8000_0000, 0xff00_0000, 0xffff_ffff].repeat(4),
        });
    case.state.capture.sessions[0].content = Content::Output { cursor: true };
    case.state.pointer.hover.position = (16.0, 16.0);
    let covered = wm_capture::overlay::Covered {
        rect: Rect::new(0, 0, case.state.w, case.state.h),
        mode: wm_core::config::ExcludeMode::Mask,
    };
    case.state.capture.exclude.layout.covered.push(covered);
    case.deliver();

    assert_eq!(case.delivered(), 1);
    let pixels = case.pixels();
    assert!(
        !pixels.contains(&SHOWN),
        "cursor blending over an excluded rect leaked cleartext source pixels"
    );
    let mut expected_blend = u32::from_le_bytes(mask);
    wm_core::sprite::blend_pixel(&mut expected_blend, 0x8000_0000);
    let blend_at = (16 * case.state.w as usize + 17) * 4;
    assert_eq!(
        &pixels[blend_at..blend_at + 4],
        &expected_blend.to_le_bytes(),
        "semi-transparent cursor pixel must blend over the mask color, not cleartext source"
    );
    assert!(
        pixels.as_chunks::<4>().0.iter().any(|&px| px != mask),
        "cursor sprite must still be drawn over the redacted pixels"
    );
}

#[stilra_unit::test]
fn handoff_finish_does_not_complete_replacement_frame_with_destroyed_frames_copy() {
    use wm_capture::damage::FrameDamage;
    use wm_capture_model::session::InFlight;
    use wm_capture_ops::jobs::Finished;
    use wm_capture_ops::jobs::Outcome;

    let mut case = LockedCapture::new(false);
    // Perform one delivery so session.slots[0] is populated.
    case.deliver();
    assert_eq!(case.delivered(), 1);

    let session_id = case.state.capture.sessions[0].id;
    let handle = case._display.handle();
    let old_obj = case
        ._client
        .create_resource::<ExtImageCopyCaptureFrameV1, _, State>(
            &handle,
            1,
            wm_capture_proto::Data(FrameData::new(session_id)),
        )
        .unwrap();
    let new_obj = case
        ._client
        .create_resource::<ExtImageCopyCaptureFrameV1, _, State>(
            &handle,
            1,
            wm_capture_proto::Data(FrameData::new(session_id)),
        )
        .unwrap();

    let crop = Rect::new(0, 0, case.state.w, case.state.h);
    let session = &mut case.state.capture.sessions[0];
    session.slots[0].target.begin().unwrap();
    session.copying = Some(InFlight {
        frame: Some(wm::testing::internals::capture::ext_frame(old_obj)),
        masked: false,
        index: 0,
        damage: FrameDamage::full(crop),
        cursor: None,
        shown_ns: 1,
        submit_ns: 0,
    });
    // The earlier frame was destroyed and replaced by a newly created frame before finish().
    session.frame = Some(Frame::new(
        wm::testing::internals::capture::ext_frame(new_obj.clone()),
        crop,
    ));

    let done = Finished {
        owner: wm_capture_ops::jobs::Owner::Session(session_id),
        outcome: Outcome::Copied,
        worker_ns: 0,
        ring: None,
    };
    let mut trace = wm_trace_model::Trace::new(None, 0).unwrap();
    wm_capture_model::handoff::finish(session, &done, &mut trace).unwrap();

    assert!(
        session
            .frame
            .as_ref()
            .is_some_and(|frame| frame.object.is_ext(&new_obj)),
        "in-flight copy for an earlier destroyed frame must not consume or complete the new frame"
    );
}
