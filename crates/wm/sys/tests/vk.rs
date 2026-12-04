use std::io::{Error, Result};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use wm_sys::event::{Poll, Timer};
use wm_sys::vk::{Device, Format};

fn manifest(driver: &str) -> Result<PathBuf> {
    for key in ["VK_DRIVER_FILES", "VK_ICD_FILENAMES"] {
        if let Some(paths) = std::env::var_os(key) {
            for path in std::env::split_paths(&paths) {
                if path
                    .file_name()
                    .and_then(|f| f.to_str())
                    .is_some_and(|f| f.starts_with(&format!("{driver}_icd")))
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
fn run(driver: &str, node: u64) -> Result<()> {
    let status = Command::new(std::env::current_exe()?)
        .args(["--exact", "device_flow", "--nocapture"])
        .env("VK_DRIVER_FILES", manifest(driver)?)
        .env_remove("VK_ICD_FILENAMES")
        .env("VK_LOADER_LAYERS_DISABLE", "*")
        .env("WM_VK_FLOW_NODE", node.to_string())
        .status()?;
    if !status.success() {
        return Err(Error::other(format!("{driver} child failed")));
    }
    Ok(())
}
#[test]
fn device_flow() -> Result<()> {
    if let Some(node) = std::env::var_os("WM_VK_FLOW_NODE") {
        let node = node.to_str().unwrap().parse().unwrap();
        let poll = Poll::new()?;
        let deadline = Timer::new()?;
        poll.watch(deadline.as_fd(), 2)?;
        deadline.set(5_000_000_000)?;
        let baseline = std::fs::read_dir("/proc/self/fd")?.count();
        for _ in 0..2 {
            let mut dev = Device::open(node)?;
            for f in [Format::XR24, Format::AR24, Format::XR30, Format::AR30] {
                dev.modifiers(f)?;
            }
            for _ in 0..2 {
                let fd = dev.submit()?;
                poll.watch(fd.as_fd(), 1)?;
                assert_eq!(poll.wait()?, 1, "sync_file timeout");
                poll.unwatch(fd.as_fd())?;
            }
            {
                let graphics =
                    std::rc::Rc::new(wm_sys::vk::QuadPipelines::new(std::rc::Rc::new(dev))?);
                let output = wm_sys::vk::OutputTarget::new(graphics.clone(), 64, 32)?;
                drop(output.export_dmabuf()?);
                let mut canvas = wm_sys::vk::Canvas::new(graphics, 64, 32)?;
                let mut paint = canvas.begin()?;
                paint.fill(
                    wm_sys::vk::Area {
                        x: 0,
                        y: 0,
                        width: 64,
                        height: 32,
                    },
                    [1.0, 0.0, 0.0, 1.0],
                )?;
                let fd = paint.submit()?;
                poll.watch(fd.as_fd(), 1)?;
                assert_eq!(poll.wait()?, 1);
                assert!(
                    canvas
                        .dump()?
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| *p == [0, 0, 255, 255])
                );
                poll.unwatch(fd.as_fd())?;
            }
            assert_eq!(
                std::fs::read_dir("/proc/self/fd")?.count(),
                baseline,
                "fd leak"
            );
        }
        return Ok(());
    }
    run("lvp", 0)?;
    let dri = Path::new("/sys/class/drm");
    if dri.exists() {
        for e in std::fs::read_dir(dri)? {
            let e = e?;
            if !e.file_name().to_string_lossy().starts_with("renderD") {
                continue;
            }
            if std::fs::read_link(e.path().join("device/driver"))
                .is_ok_and(|p| p.ends_with("amdgpu"))
            {
                let node = Path::new("/dev/dri").join(e.file_name());
                if node.exists() {
                    run("radeon", std::fs::metadata(node)?.rdev())?;
                }
            }
        }
    }
    Ok(())
}
