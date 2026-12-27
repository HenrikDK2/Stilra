use super::*;
use stilra_dbus::Message;

#[test]
fn paint_premultiplies_every_alpha_and_reuses_the_result() {
    let image = Image {
        width: 16,
        height: 16,
        stride: 64,
        alpha: true,
        pixels: (0..=255).flat_map(|a| [255, 128, 1, a]).collect(),
        paint_pixels: OnceCell::new(),
    };
    image.paint(|size, pixels| {
        assert_eq!(size, (16, 16));
        assert_eq!(pixels.len(), 256);
        for (a, pixel) in (0u32..).zip(pixels) {
            let half = ((128 * a + 127) / 255) as u8;
            assert_eq!(
                pixel.to_be_bytes(),
                [a as u8, a as u8, half, u8::from(a >= 128)]
            );
        }
    });
    let cached = image.paint_pixels.get().unwrap();
    image.paint(|_, pixels| assert_eq!(pixels.as_ptr(), cached.as_ptr()));
}

#[test]
fn padded_image_matches_in_both_decoders_and_rejects_truncation() {
    let mut message = Message::signal("/a", "org.example.I", "Changed", vec![]);
    message.serial = 1;
    for length in [6, 7, 8, 9] {
        message.body = vec![Value::Struct(vec![
            Value::I32(1),
            Value::I32(2),
            Value::I32(4),
            Value::Bool(false),
            Value::I32(8),
            Value::I32(3),
            Value::Bytes((0..length).collect()),
        ])];
        let wire = message.encode().unwrap();
        for decode in [Message::decode, Message::decode_packed] {
            let body = decode(&wire).unwrap().body;
            let image = Image::parse(&body[0]);
            if matches!(length, 7 | 8) {
                let image = image.unwrap();
                assert_eq!(image.pixels, [0, 1, 2, 4, 5, 6]);
                image.paint(|_, pixels| assert_eq!(pixels, [0xff000102, 0xff040506]));
            } else {
                assert!(image.is_none());
            }
        }
    }
}

#[test]
fn file_icons_paint_with_the_same_alpha_as_raw_data() {
    let file = std::env::temp_dir().join(stilra_os_api::random::hex(12).unwrap());
    let pixels = vec![0x00ff0000, 0x80ff0000];
    let png = stilra_image_encode::Png::encode(&stilra_image_api::Image {
        width: 2,
        height: 1,
        pixels,
    })
    .unwrap();
    std::fs::write(&file, png).unwrap();
    let image = Image::resolve(file.to_str().unwrap(), true).unwrap();
    std::fs::remove_file(file).unwrap();
    let raw = Image::parse(&Value::Struct(vec![
        Value::I32(2),
        Value::I32(1),
        Value::I32(8),
        Value::Bool(true),
        Value::I32(8),
        Value::I32(4),
        Value::Bytes(vec![255, 0, 0, 0, 255, 0, 0, 128]),
    ]))
    .unwrap();
    raw.paint(|_, expected| image.paint(|_, actual| assert_eq!([actual[0], actual[95]], expected)));
}
