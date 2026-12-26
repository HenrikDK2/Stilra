use super::*;
use crate::{AnimationState, Frame, WindowInfo};

fn round_trip<T: Wire + PartialEq + std::fmt::Debug>(value: T) {
    let mut out = Writer::default();
    value.put(&mut out);
    assert_eq!(decode::<T>(&out.into_bytes()).unwrap(), value);
}

#[test]
fn values_and_requests_round_trip() {
    round_trip(Request::Boot(Options::default()));
    round_trip(Request::Input(Input::TouchMotion {
        slot: 2,
        x: 1.5,
        y: -3.0,
    }));
    round_trip(Request::CreateWindow(3, "demo".into(), 0x20_60_c0));
    round_trip(vec![WindowInfo {
        id: 7,
        app_id: Some("files".into()),
        title: "Files".into(),
        rect: Some([1, 2, 3, 4]),
        content: None,
        drawn: Some([0, 0, 10, 10]),
        opacity: 100,
        floating: true,
        workspace: Some(1),
    }]);
    round_trip(AnimationState {
        tracks: vec![(4, "open")],
        running: true,
        settled: false,
    });
    round_trip(Frame {
        width: 2,
        height: 1,
        bgra: vec![1, 2, 3, 4, 5, 6, 7, 8],
    });
    round_trip(Err::<String, String>("refused".into()));
}

#[test]
fn messages_carry_descriptors() {
    let (left, right) = UnixStream::pair().unwrap();
    let (spare, _other) = UnixStream::pair().unwrap();
    send(&left, &Request::Ctl("hdr status".into()), &[spare.as_fd()]).unwrap();
    let mut fds = Vec::new();
    let payload = receive(&right, &mut fds).unwrap().unwrap();
    assert_eq!(
        decode::<Request>(&payload).unwrap(),
        Request::Ctl("hdr status".into())
    );
    assert_eq!(fds.len(), 1);
    drop(left);
    assert!(receive(&right, &mut fds).unwrap().is_none());
}

#[test]
fn bad_payloads_fail_without_panicking() {
    assert!(decode::<Request>(&[200]).is_err());
    assert!(decode::<Vec<u32>>(&[255, 255, 255, 255, 0, 0, 0, 0]).is_err());
    assert!(decode::<bool>(&[1, 0]).is_err());
}

#[test]
fn codes_round_trip_through_bytes() {
    let codes = crate::Codes {
        width: 2,
        height: 1,
        maxval: 1023,
        rgb: vec![[1, 1023, 512], [0, 7, 65535]],
    };
    let bytes = codes.le_bytes();
    assert_eq!(bytes.len(), 12);
    assert_eq!(crate::Codes::from_le_bytes(2, 1, 1023, &bytes), codes);
}

#[test]
fn inconsistent_frame_lengths_are_rejected() {
    for width in [1, usize::MAX] {
        let mut out = Writer::default();
        Frame {
            width,
            height: 2,
            bgra: vec![0; 4],
        }
        .put(&mut out);
        assert!(decode::<Frame>(&out.into_bytes()).is_err());
        let mut out = Writer::default();
        crate::Codes {
            width,
            height: 2,
            maxval: 255,
            rgb: vec![[1; 3]],
        }
        .put(&mut out);
        assert!(decode::<crate::Codes>(&out.into_bytes()).is_err());
    }
}

#[test]
#[should_panic(expected = "codes for 1x1")]
fn partial_pixel_is_not_discarded() {
    crate::Codes::from_le_bytes(1, 1, 255, &[0; 7]);
}
