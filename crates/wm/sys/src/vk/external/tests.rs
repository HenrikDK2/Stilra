use super::*;
use crate::{
    dmabuf::Udmabuf,
    event::{Poll, Timer},
    memory::OutputMemory,
};
use std::os::unix::fs::MetadataExt;
use std::process::Command;

fn verify(copy: &Copy, expected: &[u8]) -> Result<()> {
    let poll = Poll::new()?;
    let timeout = Timer::new()?;
    timeout.set(5_000_000_000)?;
    poll.watch(timeout.as_fd(), 2)?;
    poll.watch(copy.completion(), 1)?;
    assert_eq!(poll.wait()?, 1, "copy timeout");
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
        dev.copy_dmabuf(64, 32, Format::AR24, 0, &[plane(4)])
            .is_err()
    );
    // A caller can cancel after allocation or submission. Exercise both unwind paths
    // while the same device remains live for the subsequent verified copy.
    let abort = |submit: bool| -> Result<()> {
        let mut work = Work::new(dev)?;
        let (_, fence) = work.import(64, 32, Format::AR24, 0, &[plane(512)])?;
        work.destination(64 * 32 * 4)?;
        work.begin()?;
        work.record_copy(64, 32);
        if submit {
            work.submit(Some(fence))?;
        }
        Err(Error::other("caller cancelled"))
    };
    for submit in [false, true] {
        assert_eq!(abort(submit).unwrap_err().to_string(), "caller cancelled");
    }
    let copy = dev.copy_dmabuf(64, 32, Format::AR24, 0, &[plane(512)])?;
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
    let mut w = Work::new(dev)?;
    let f = ProducerFns::load(dev.instance.f.device_proc, dev.device)?;
    let mods = ImageDrmFormatModifierListCreateInfoEXT {
        drm_format_modifier_count: 1,
        p_drm_format_modifiers: &modifier.value,
        ..Default::default()
    };
    w.create_image(64, 64, 44, 2, from_ref(&mods).cast())?;
    let mut req = MemoryRequirements::default();
    // SAFETY: query live image before allocating dedicated exportable memory.
    unsafe {
        (w.f.image_req)(dev.device, w.image, &mut req);
    }
    let export = ExportMemoryAllocateInfo {
        handle_types: 512,
        ..Default::default()
    };
    w.image_memory(req, from_ref(&export).cast())?;
    w.begin()?;
    let range = record::color();
    let init = ImageMemoryBarrier {
        src_queue_family_index: u32::MAX,
        dst_queue_family_index: u32::MAX,
        old_layout: 0,
        new_layout: 7,
        dst_access_mask: 0x1000,
        image: w.image,
        subresource_range: range,
        ..Default::default()
    };
    let release = ImageMemoryBarrier {
        src_queue_family_index: dev.family,
        dst_queue_family_index: u32::MAX - 2,
        old_layout: 7,
        new_layout: 1,
        src_access_mask: 0x1000,
        dst_access_mask: 0,
        ..init
    };
    // SAFETY: dedicated bound image; recording transitions around a full-image clear to opaque red.
    unsafe {
        check(
            (w.f.bind_image)(dev.device, w.image, w.image_mem, 0),
            "vkBindImageMemory",
        )?;
        (w.f.barrier)(w.cmd, 1, 0x1000, 0, 0, null(), 0, null(), 1, &init);
        (f.clear)(w.cmd, w.image, 7, &[1., 0., 0., 1.], 1, &range);
        (w.f.barrier)(w.cmd, 0x1000, 0x2000, 0, 0, null(), 0, null(), 1, &release);
    }
    let written = w.submit(None)?;
    let get = MemoryGetFdInfoKHR {
        memory: w.image_mem,
        handle_type: 512,
        ..Default::default()
    };
    let mut raw = -1;
    // SAFETY: allocation requested DMA_BUF export; success transfers a new fd.
    let fd = unsafe {
        check(
            (f.memory_fd)(dev.device, &get, &mut raw),
            "vkGetMemoryFdKHR",
        )?;
        OwnedFd::from_raw_fd(raw)
    };
    import_sync_file(fd.as_fd(), Access::Write, written.as_fd())?;
    let mut planes = Vec::new();
    for index in 0..modifier.planes {
        let sub = ImageSubresource {
            aspect_mask: 0x80 << index,
            ..Default::default()
        };
        let mut layout = SubresourceLayout::default();
        // SAFETY: query modifier memory plane within advertised count.
        unsafe {
            (f.layout)(dev.device, w.image, &sub, &mut layout);
        }
        planes.push(Plane {
            fd: fd.as_fd(),
            offset: layout.offset,
            stride: layout.row_pitch.try_into().unwrap(),
        });
    }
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
            for m in mods {
                if dev.features(44, m.value, 2)? & 2 != 0 && dev.features(44, m.value, 1)? & 4 != 0
                {
                    gpu_source(&dev, m)?;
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
    for e in std::fs::read_dir("/sys/class/drm")? {
        let e = e?;
        if e.file_name().to_string_lossy().starts_with("renderD")
            && std::fs::read_link(e.path().join("device/driver"))
                .is_ok_and(|p| p.ends_with("amdgpu"))
        {
            run(std::fs::metadata(std::path::Path::new("/dev/dri").join(e.file_name()))?.rdev())?;
        }
    }
    Ok(())
}
