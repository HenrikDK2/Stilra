use std::{io, os::fd::AsFd};
use stilra_sys::{
    dmabuf::{
        Access, Udmabuf, export_sync_file, exporter_name, import_sync_file, map_system_memory,
        sync_end, sync_file_ready, sync_start,
    },
    drm::Card,
    memory::OutputMemory,
};

fn optional_device<T>(path: &str, result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
            ) =>
        {
            eprintln!("SKIP {path}: {err}");
            Ok(None)
        }

        other => other.map(Some),
    }
}

#[test]
fn udmabuf_round_trip() -> io::Result<()> {
    let Some(udmabuf) = optional_device("/dev/udmabuf", Udmabuf::open())? else {
        return Ok(());
    };

    // The memfd's second page reads first through the list, so the list case rotates.
    let (mut backing, file) = OutputMemory::wayland_pool(8192)?;
    let pattern: Vec<_> = (0..8192).map(|i| (i / 4096 + i % 251) as u8).collect();
    backing.copy(0, &pattern)?;
    assert!(map_system_memory(file.as_fd(), 8192).is_err());

    let single = udmabuf.create(file.as_fd(), 0, 8192)?;
    let list = udmabuf.create_list(&[(file.as_fd(), 4096, 4096), (file.as_fd(), 0, 4096)])?;

    for (dmabuf, reversed) in [(&single, false), (&list, true)] {
        let fd = dmabuf.as_fd();
        assert_eq!(exporter_name(fd)?, "udmabuf");
        let fence = export_sync_file(fd, Access::ReadWrite)?;
        assert!(sync_file_ready(fence.as_fd())?);
        import_sync_file(fd, Access::Write, fence.as_fd())?;

        let mapping = map_system_memory(fd, 8192)?;
        let mut bytes = vec![0; 8192];
        sync_start(fd, Access::Read)?;
        let copied = mapping.copy_rows(0, 8192, &mut bytes, 8192, 8192, 1);
        sync_end(fd, Access::Read)?;
        assert!(copied);

        if reversed {
            bytes.rotate_left(4096);
        }

        assert_eq!(bytes, pattern);
    }

    // Importing one dma-buf twice shares a GEM handle that outlives either import.
    let path = "/dev/dri/renderD128";
    let Some(card) = optional_device(path, Card::open(path, true))? else {
        return Ok(());
    };

    let first = card.import_dmabuf(single.as_fd())?;
    let second = card.clone().import_dmabuf(single.as_fd())?;
    assert_eq!(first.id(), second.id());
    drop(first);
    let exported = second.export()?;
    drop(second);
    let again = card.import_dmabuf(exported.as_fd())?;
    assert_eq!(exporter_name(again.export()?.as_fd())?, "udmabuf");

    Ok(())
}
