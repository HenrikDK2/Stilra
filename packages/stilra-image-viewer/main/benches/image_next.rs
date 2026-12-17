//! Image viewer next-image latency (switch `image-view-prefetch`) over a folder of 6 MP JPEGs.
//!
//! One iteration browses the folder as a person would: it opens the first image, then steps to
//! each next one, waiting until every image is shown and viewing it for `VIEWING_MS`. Mean
//! show latency is (time per iteration - `IMAGES` x `VIEWING_MS`) / `IMAGES`; the first open
//! of each iteration is always a cold decode. `--counters` adds peak bytes, prefetched
//! pictures included.

use std::{fs, os::fd::AsFd, path::PathBuf, thread, time::Duration};

use stilra_app::image_view::{ImageLoader, motion_from_config};
use stilra_app::ui::widgets::ImageView;
use stilra_microbench::{Bench, CountingAlloc};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[path = "../../../../libs/toolkit/image/tests/jpeg_encoder/mod.rs"]
mod jpeg_encoder;

const VIEWING_MS: u64 = 400;
const IMAGES: u8 = 6;
const SIZE: (usize, usize) = (3072, 2048);

fn main() {
    let mut bench = Bench::from_args();
    let dir = std::env::temp_dir().join(format!("stilra-image-next-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let paths: Vec<PathBuf> = (0..IMAGES)
        .map(|index| {
            let mut rgb = jpeg_encoder::smooth(SIZE.0, SIZE.1);
            rgb.iter_mut()
                .for_each(|p| p[2] = p[2].wrapping_add(index * 40));
            let path = dir.join(format!("{index}.jpg"));
            fs::write(&path, jpeg_encoder::encode(&rgb, SIZE, false, (2, 2), None)).unwrap();
            path
        })
        .collect();

    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    let ready = loader.readiness();

    bench.run_switch(
        "image_view/browse-6x6mp-jpeg",
        "image-view-prefetch",
        || {
            for index in 0..paths.len() {
                let mut view = ImageView::new(paths.clone(), index, &mut loader);

                while !loader.receive(Some(&mut view)).unwrap() {
                    stilra_sys::event::wait_readable(ready.as_fd(), Duration::from_secs(10))
                        .unwrap();
                }

                thread::sleep(Duration::from_millis(VIEWING_MS));
            }
        },
    );

    fs::remove_dir_all(dir).unwrap();
}
