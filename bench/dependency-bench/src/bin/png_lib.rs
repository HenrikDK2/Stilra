use dependency_bench::{data, run};

fn main() {
    for (case, file) in [
        ("png-wallpaper-5120x1440", "wallpaper.png"),
        ("png-photo-1920x1080", "photo.png"),
    ] {
        let bytes = data(file);
        run(&format!("lib png-0.18.1 {case}"), || {
            let mut decoder = png::Decoder::new(std::io::Cursor::new(&bytes[..]));
            decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
            let mut reader = decoder.read_info().unwrap();
            let mut buf = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut buf).unwrap();
            dependency_bench::pack_rgba(&buf).len()
        });
    }
}
