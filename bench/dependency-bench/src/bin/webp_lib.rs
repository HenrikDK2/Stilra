use dependency_bench::{data, run};

fn main() {
    for (case, file) in [
        ("webp-lossy-1024x576", "photo.webp"),
        ("webp-lossless-1024x576", "photo-ll.webp"),
    ] {
        let bytes = data(file);
        run(&format!("lib image-webp-0.2.5 {case}"), || {
            let mut decoder =
                image_webp::WebPDecoder::new(std::io::Cursor::new(&bytes[..])).unwrap();
            let mut buf = vec![0; decoder.output_buffer_size().unwrap()];
            decoder.read_image(&mut buf).unwrap();
            if decoder.has_alpha() {
                dependency_bench::pack_rgba(&buf).len()
            } else {
                dependency_bench::pack_rgb(&buf).len()
            }
        });
    }
}
