//! One shm-sized commit (1280x1024, 5 MiB) uploaded per iteration on the software device:
//! through staging, pinned in place, and as four coalesced-away bands. Run with
//! `just bench wm upload --counters`; `gpu.sim.*` counters are simulated.

use stilra_microbench::Bench;
use stilra_sys::memory::PixelMemory;
use stilra_sys_vulkan::vk::{Area, sim_counters};
use wm_gpu::Selection;

const W: u32 = 1280;
const H: u32 = 1024;

fn main() {
    let mut bench = Bench::from_args();
    let mut renderer = match Selection::Software
        .open::<stilra_sys_vulkan::vk::Canvas>("headless", (W as i32, H as i32))
    {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipped: no Vulkan device ({error})");
            return;
        }
    };

    renderer.direct = false;
    sim_counters::register_bench();

    let bytes = (W * H * 4) as usize;
    let mut pixels = PixelMemory::for_full_write(bytes);
    pixels
        .iter_mut()
        .enumerate()
        .for_each(|(i, b)| *b = i as u8);
    let (pin, offset) = (pixels.pin().expect("anonymous mapping"), 0);
    let whole = Area {
        x: 0,
        y: 0,
        width: W,
        height: H,
    };

    for mode in ["staged-full", "pinned-full", "staged-4-bands"] {
        bench.run(&format!("upload/{mode}"), || {
            let mut uploads = renderer.canvas.uploads().unwrap();
            uploads.texture(1, W, H, false).unwrap();

            match mode {
                "staged-full" => uploads.write(1, whole, &pixels, &[]).unwrap(),
                "pinned-full" => {
                    let ok = uploads
                        .write_pinned(1, whole, &pin, offset, W as usize * 4)
                        .unwrap();
                    assert!(ok, "pinned import refused");
                }
                _ => {
                    for band in 0..4 {
                        let area = Area {
                            y: (band * H / 4) as i32,
                            height: H / 4,
                            ..whole
                        };
                        uploads.write(1, area, &pixels, &[]).unwrap();
                    }
                }
            }

            drop(uploads.paint().unwrap().submit().unwrap());
            renderer.canvas.completed().unwrap();
        });
    }
}
