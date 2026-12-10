use dependency_bench::{data, run, wanted};
use stilra_image::JpegScale;

fn main() {
    for (case, file) in [
        ("png-wallpaper-5120x1440", "wallpaper.png"),
        ("png-photo-1920x1080", "photo.png"),
        ("png-wallpaper-3840x2160", "wallpaper-4k.png"),
        ("png-wallpaper-7680x4320", "wallpaper-8k.png"),
        ("jpeg-baseline-1920x1080", "photo-base.jpg"),
        ("jpeg-progressive-1920x1080", "photo-prog.jpg"),
        ("gif-256", "gif-256.gif"),
        ("webp-lossy-1024x576", "photo.webp"),
        ("webp-lossless-1024x576", "photo-ll.webp"),
    ] {
        let name = format!("own {case}");
        if !wanted(&name) {
            continue;
        }
        let bytes = data(file);
        run(&name, || {
            stilra_image::decode(&bytes)
                .map(|i| i.pixels.len())
                .unwrap()
        });
    }

    for (file, tag) in [
        ("photo-base.jpg", "baseline-1920x1080"),
        ("photo-prog.jpg", "progressive-1920x1080"),
        ("photo-12mp-base.jpg", "baseline-4000x3000"),
        ("photo-12mp-prog.jpg", "progressive-4000x3000"),
    ] {
        for (scale, scale_name) in [
            (JpegScale::Half, "half"),
            (JpegScale::Quarter, "quarter"),
            (JpegScale::Eighth, "eighth"),
        ] {
            let name = format!("own jpeg-{tag}-{scale_name}");
            if !wanted(&name) {
                continue;
            }
            let jpeg = data(file);
            run(&name, || {
                stilra_image::decode_jpeg(&jpeg, scale, 1)
                    .map(|i| i.pixels.len())
                    .unwrap()
            });
        }
    }
}
