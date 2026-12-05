use std::io::{Error, Result};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_sys::event::{Poll, Timer};
use stilra_sys::vk::{Device, Format};

/// Poll token of submission sync_files.
const SYNC_FILE_TOKEN: u64 = 1;

/// Poll token of the timeout timer.
const DEADLINE_TOKEN: u64 = 2;

/// Whole-flow timeout: 5 s in nanoseconds.
const DEADLINE_NS: u64 = 5_000_000_000;

/// Child-process variable carrying the render node `dev_t` to test.
const NODE_VARIABLE: &str = "WM_VK_FLOW_NODE";

/// ICD manifest of `driver` from the loader variables or the standard directories.
fn manifest(driver: &str) -> Result<PathBuf> {
    for key in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"] {
        if let Some(paths) = std::env::var_os(key) {
            for path in std::env::split_paths(&paths) {
                if path
                    .file_name()
                    .and_then(|file_name| file_name.to_str())
                    .is_some_and(|file_name| file_name.starts_with(&format!("{driver}_icd")))
                {
                    return Ok(path);
                }
            }
        }
    }

    let roots = [
        "/run/opengl-driver/share/vulkan/icd.d",
        "/usr/share/vulkan/icd.d",
        "/etc/vulkan/icd.d",
    ];

    for dir in roots {
        for suffix in [".x86_64.json", ".json"] {
            let path = Path::new(dir).join(format!("{driver}_icd{suffix}"));

            if path.exists() {
                return Ok(path);
            }
        }
    }

    Err(Error::other(format!("missing {driver} ICD manifest")))
}

/// Reruns `device_flow` in a child restricted to `driver`, testing render node `node`.
fn run(driver: &str, node: u64) -> Result<()> {
    let status = Command::new(std::env::current_exe()?)
        .args(["--exact", "device_flow", "--nocapture"])
        .env("VK_DRIVER_FILES", manifest(driver)?)
        .env_remove("VK_ICD_FILENAMES")
        .env("VK_LOADER_LAYERS_DISABLE", "*")
        .env(NODE_VARIABLE, node.to_string())
        .status()?;
    if !status.success() {
        return Err(Error::other(format!("{driver} child failed")));
    }

    Ok(())
}

/// Draws a fill and a rounded texture into a 64x32 canvas and checks sampled pixels.
fn check_output(device: Device, poll: &Poll) -> Result<()> {
    use std::rc::Rc;
    use stilra_sys::vk::{Area, Canvas, OutputTarget, QuadPipelines};
    let graphics = Rc::new(QuadPipelines::new(Rc::new(device))?);
    let output = OutputTarget::new(graphics.clone(), 64, 32)?;
    drop(output.export_dmabuf()?);
    let mut canvas = Canvas::new(graphics, 64, 32)?;
    let mut uploads = canvas.uploads()?;
    let image = Area {
        x: 0,
        y: 0,
        width: 16,
        height: 16,
    };

    assert!(uploads.texture(1, 16, 16, false)?);
    let pixels = [0; 16 * 16 * 4];
    uploads.write(1, image, &pixels, &[Some([255, 0, 0, 255]); 16])?;
    let mut paint = uploads.paint();
    paint.fill(
        Area {
            width: 64,
            height: 32,
            ..image
        },
        [1.0, 0.0, 0.0, 1.0],
    )?;
    paint.rounded(
        1,
        image,
        image,
        stilra_sys::shaders::Rounded {
            border: [0.0, 1.0, 0.0, 1.0],
            size: [16.0, 16.0],
            radius: 8.0,
            width: 2.0,
            opacity: 1.0,
        },
    )?;

    let fd = paint.submit()?;
    poll.watch(fd.as_fd(), SYNC_FILE_TOKEN)?;
    assert_eq!(poll.wait()?, SYNC_FILE_TOKEN);
    let dump = canvas.dump()?;
    let pixels = dump.as_chunks::<4>().0;
    assert_eq!(pixels[0], [0, 0, 255, 255], "transparent corner");
    assert_eq!(pixels[64 + 8], [0, 255, 0, 255], "border");
    assert_eq!(pixels[8 * 64 + 8], [255, 0, 0, 255], "texture");
    assert_eq!(pixels[31 * 64 + 63], [0, 0, 255, 255], "background");

    poll.unwatch(fd.as_fd())
}

/// Child side of `device_flow`: opens the device twice, submitting and drawing each
/// time, and checks that no descriptors leak.
fn device_flow_child(node: u64) -> Result<()> {
    let poll = Poll::new()?;
    let deadline = Timer::new()?;
    poll.watch(deadline.as_fd(), DEADLINE_TOKEN)?;
    deadline.set(DEADLINE_NS)?;

    let baseline = std::fs::read_dir("/proc/self/fd")?.count();

    for _ in 0..2 {
        let mut dev = Device::open(node)?;

        for format in [Format::XR24, Format::AR24, Format::XR30, Format::AR30] {
            dev.modifiers(format)?;
        }

        for _ in 0..2 {
            let fd = dev.submit()?;
            poll.watch(fd.as_fd(), SYNC_FILE_TOKEN)?;
            assert_eq!(poll.wait()?, SYNC_FILE_TOKEN, "sync_file timeout");
            poll.unwatch(fd.as_fd())?;
        }

        check_output(dev, &poll)?;
        assert_eq!(
            std::fs::read_dir("/proc/self/fd")?.count(),
            baseline,
            "fd leak"
        );
    }

    Ok(())
}

/// Runs the flow on lavapipe, then on every amdgpu render node.
#[test]
fn device_flow() -> Result<()> {
    if let Some(node) = std::env::var_os(NODE_VARIABLE) {
        let node = node.to_str().unwrap().parse().unwrap();
        return device_flow_child(node);
    }

    run("lvp", 0)?;
    let dri = Path::new("/sys/class/drm");

    if dri.exists() {
        for entry in std::fs::read_dir(dri)? {
            let entry = entry?;

            if !entry.file_name().to_string_lossy().starts_with("renderD") {
                continue;
            }

            if std::fs::read_link(entry.path().join("device/driver"))
                .is_ok_and(|driver| driver.ends_with("amdgpu"))
            {
                let node = Path::new("/dev/dri").join(entry.file_name());

                if node.exists() {
                    run("radeon", std::fs::metadata(node)?.rdev())?;
                }
            }
        }
    }

    Ok(())
}
