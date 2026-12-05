use super::*;
use crate::{
    dmabuf::Udmabuf,
    event::{Poll, Timer},
    memory::OutputMemory,
};

use std::os::unix::fs::MetadataExt;
use std::process::Command;

/// Fails only hung copies.
const COPY_TIMEOUT_NANOS: u64 = 5_000_000_000;

/// Poll token of the copy completion sync_file.
const COMPLETION_TOKEN: u64 = 1;

/// Poll token of the hung-copy timer.
const TIMEOUT_TOKEN: u64 = 2;

/// The device can render AR24 with `modifier` and export it as a dma-buf.
fn exportable(dev: &Device, modifier: super::super::Modifier) -> Result<bool> {
    let features = dev.features(
        VK_FORMAT_B8G8R8A8_UNORM,
        modifier.value,
        VK_IMAGE_USAGE_TRANSFER_DST_BIT,
    )?;
    Ok(features & VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT != 0)
}

/// The device can import an AR24 dma-buf with `modifier` as a copy source.
fn importable(dev: &Device, modifier: super::super::Modifier) -> Result<bool> {
    let features = dev.features(
        VK_FORMAT_B8G8R8A8_UNORM,
        modifier.value,
        VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
    )?;
    Ok(features & VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT != 0)
}

fn verify(copy: &Copy, expected: &[u8]) -> Result<()> {
    let poll = Poll::new()?;
    let timeout = Timer::new()?;
    timeout.set(COPY_TIMEOUT_NANOS)?;
    poll.watch(timeout.as_fd(), TIMEOUT_TOKEN)?;
    poll.watch(copy.completion(), COMPLETION_TOKEN)?;
    assert_eq!(poll.wait()?, COMPLETION_TOKEN, "copy timeout");
    assert_eq!(copy.pixels()?.unwrap(), expected);

    Ok(())
}

fn system_source(dev: &Rc<Device>) -> Result<()> {
    let (mut backing, file) = OutputMemory::wayland_pool(16384)?;
    let fd = Udmabuf::open()?.create(file.as_fd(), 0, 16384)?;
    let data: Vec<_> = (0..16384).map(|i| (i % 251) as u8).collect();
    backing.copy(0, &data)?;
    let plane = |stride| Plane {
        fd: fd.as_fd(),
        offset: 0,
        stride,
    };

    assert!(
        dev.copy_dmabuf(64, 32, Format::AR24, DRM_FORMAT_MOD_LINEAR, &[plane(4)])
            .is_err()
    );
    // A caller can cancel after allocation or submission. Exercise both unwind paths
    // while the same device remains live for the subsequent verified copy.
    let abort = |submit: bool| -> Result<()> {
        let mut work = Work::new(dev)?;
        let (_, fence) = work.import(64, 32, Format::AR24, DRM_FORMAT_MOD_LINEAR, &[plane(512)])?;
        work.host_buffer(64 * 32 * 4, VK_BUFFER_USAGE_TRANSFER_DST_BIT)?;
        work.begin()?;
        work.record_copy(&[record::full_image_region(64, 32)]);

        if submit {
            work.submit(Some(fence))?;
        }

        Err(Error::other("caller cancelled"))
    };

    for submit in [false, true] {
        assert_eq!(abort(submit).unwrap_err().to_string(), "caller cancelled");
    }

    let copy = dev.copy_dmabuf(64, 32, Format::AR24, DRM_FORMAT_MOD_LINEAR, &[plane(512)])?;
    assert_eq!(copy.stride(), 256);
    let expected: Vec<_> = data
        .as_chunks::<512>()
        .0
        .iter()
        .flat_map(|row| row[..256].iter().copied())
        .collect();

    verify(&copy, &expected)
}

fn gpu_source(dev: &Rc<Device>, modifier: super::super::Modifier) -> Result<()> {
    let (fd, layouts) = producer::export_image(
        dev,
        modifier,
        64,
        64,
        producer::Content::Solid([1., 0., 0., 1.]),
    )?;
    let planes: Vec<_> = layouts
        .iter()
        .map(|&(offset, stride)| Plane {
            fd: fd.as_fd(),
            offset,
            stride,
        })
        .collect();
    let copy = dev.copy_dmabuf(64, 64, Format::AR24, modifier.value, &planes)?;

    verify(&copy, &[0, 0, 255, 255].repeat(64 * 64))
}

#[test]
fn copy_flow() -> Result<()> {
    if let Ok(node) = std::env::var("WM_COPY_FLOW_NODE") {
        let count = || std::fs::read_dir("/proc/self/fd").unwrap().count();
        let base = count();
        {
            let dev = Rc::new(Device::open(node.parse().unwrap())?);
            system_source(&dev)?;
            let mods = dev.modifiers(Format::AR24)?;
            let mut covered = 0;

            for modifier in mods {
                if exportable(&dev, modifier)? && importable(&dev, modifier)? {
                    gpu_source(&dev, modifier)?;
                    covered += 1;
                }
            }

            assert!(covered > 0);
        }

        assert_eq!(count(), base, "fd leak");
        return Ok(());
    }

    let run = |node: u64| -> Result<()> {
        let status = Command::new(std::env::current_exe()?)
            .args(["--exact", "vk::external::tests::copy_flow", "--nocapture"])
            .env("VK_LOADER_LAYERS_DISABLE", "*")
            .env("WM_COPY_FLOW_NODE", node.to_string())
            .status()?;
        assert!(status.success());
        Ok(())
    };

    run(0)?;

    for entry in std::fs::read_dir("/sys/class/drm")? {
        let entry = entry?;

        if entry.file_name().to_string_lossy().starts_with("renderD")
            && std::fs::read_link(entry.path().join("device/driver"))
                .is_ok_and(|p| p.ends_with("amdgpu"))
        {
            let device_node = std::path::Path::new("/dev/dri").join(entry.file_name());
            run(std::fs::metadata(device_node)?.rdev())?;
        }
    }

    Ok(())
}
