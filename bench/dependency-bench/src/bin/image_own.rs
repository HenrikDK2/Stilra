use dependency_bench::{data, run};

fn main() {
    for (case, file) in [
        ("png-wallpaper-5120x1440", "wallpaper.png"),
        ("png-photo-1920x1080", "photo.png"),
        ("jpeg-baseline-1920x1080", "photo-base.jpg"),
        ("jpeg-progressive-1920x1080", "photo-prog.jpg"),
        ("gif-256", "gif-256.gif"),
        ("webp-lossy-1024x576", "photo.webp"),
        ("webp-lossless-1024x576", "photo-ll.webp"),
    ] {
        let bytes = data(file);
        run(&format!("own {case}"), || {
            stilra_image::decode(&bytes)
                .map(|i| i.pixels.len())
                .unwrap()
        });
    }
}
