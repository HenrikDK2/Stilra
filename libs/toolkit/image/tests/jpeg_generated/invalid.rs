use super::{JpegScale, decode_jpeg, encode, segment_at, smooth};

#[test]
fn duplicate_frame_headers_fail_before_scaled_decode() {
    let mut file = encode(&smooth(33, 17), (33, 17), false, (2, 2), None);
    let at = segment_at(&file, 0xc0);
    let length = usize::from(u16::from_be_bytes([file[at + 2], file[at + 3]])) + 2;
    let duplicate = file[at..at + length].to_owned();
    file.splice(at..at, duplicate);
    for scale in [JpegScale::Full, JpegScale::Quarter, JpegScale::Eighth] {
        assert_eq!(
            decode_jpeg(&file, scale, 1).err(),
            Some("duplicate JPEG frame")
        );
    }
}

#[test]
fn missing_and_zero_quantization_fail_at_every_scale() {
    let good = encode(&smooth(33, 17), (33, 17), false, (2, 2), None);
    let pos = good.windows(2).position(|w| w == [255, 219]).unwrap();
    for offset in [4, 5] {
        let mut file = good.clone();
        file[pos + offset] = if offset == 4 { 3 } else { 0 };
        for scale in [JpegScale::Full, JpegScale::Quarter, JpegScale::Eighth] {
            assert!(decode_jpeg(&file, scale, 1).is_err(), "{offset} {scale:?}");
        }
    }
}
