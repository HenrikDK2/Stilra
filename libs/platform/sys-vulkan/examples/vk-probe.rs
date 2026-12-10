use std::io::{Error, Result};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Instant;
use stilra_sys_vulkan::vk::{Device, Format};

/// Proportional set size of this process, in KiB.
fn pss_kib() -> Result<i64> {
    let rollup = std::fs::read_to_string("/proc/self/smaps_rollup")?;
    rollup
        .lines()
        .find_map(|line| {
            line.strip_prefix("Pss:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .ok_or_else(|| Error::other("missing Pss in smaps_rollup"))
}

/// Prints device name, init time, PSS growth and per-format modifiers for the render
/// node given as argument (default renderD128) or lavapipe with `--lavapipe`.
fn main() -> Result<()> {
    // Device::open requires the variable from process start: re-exec with it set.
    if std::env::var_os("VK_LOADER_LAYERS_DISABLE").as_deref() != Some("*".as_ref()) {
        return Err(Command::new(std::env::current_exe()?)
            .args(std::env::args_os().skip(1))
            .env("VK_LOADER_LAYERS_DISABLE", "*")
            .exec());
    }

    let arg = std::env::args().nth(1);

    let node = if arg.as_deref() == Some("--lavapipe") {
        0
    } else {
        std::fs::metadata(arg.as_deref().unwrap_or("/dev/dri/renderD128"))?.rdev()
    };

    let before = pss_kib()?;
    let start = Instant::now();
    let device = Device::open(node)?;
    let init = start.elapsed();
    let delta = pss_kib()? - before;
    println!(
        "{} ({}) init {:.3} ms, PSS {delta:+} KiB",
        device.name(),
        device.driver(),
        init.as_secs_f64() * 1000.
    );

    println!("Y'CbCr sampling: {}", device.samples_ycbcr());

    let formats = [
        Format::XR24,
        Format::AR24,
        Format::XR30,
        Format::AR30,
        Format::NV12,
        Format::P010,
        Format::YUYV,
        Format::YU12,
    ];

    for format in formats {
        print!("{format:?}:");

        for modifier in device.modifiers(format)? {
            print!(
                " {:#x}(planes={},import={},export={})",
                modifier.value, modifier.planes, modifier.importable, modifier.exportable
            );
        }

        println!();
    }

    Ok(())
}
