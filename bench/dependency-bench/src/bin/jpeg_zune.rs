use dependency_bench::{data, run};

fn main() {
    for (case, file) in [
        ("jpeg-baseline-1920x1080", "photo-base.jpg"),
        ("jpeg-progressive-1920x1080", "photo-prog.jpg"),
    ] {
        let bytes = data(file);
        run(&format!("lib zune-jpeg-0.5.15 {case}"), || {
            let options = zune_jpeg::zune_core::options::DecoderOptions::default()
                .jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::RGBA);
            let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
                zune_jpeg::zune_core::bytestream::ZCursor::new(&bytes[..]),
                options,
            );
            dependency_bench::pack_rgba(&decoder.decode().unwrap()).len()
        });
    }
}
