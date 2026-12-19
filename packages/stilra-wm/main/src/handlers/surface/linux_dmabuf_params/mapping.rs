use super::{Error, is_half_float};
use std::{
    fs::File,
    io::{Seek, SeekFrom},
    os::fd::AsFd,
};
use stilra_sys::memory::Mapping;
use stilra_sys_dmabuf::dmabuf;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum LinearMap {
    Udmabuf,
    CpuFallback,
    None,
}

pub(super) fn linear_map_mode(
    format: &[u8; 4],
    exporter: &str,
    modifier: u64,
    software_flow: bool,
    cpu_fallback: bool,
    is_yuv: bool,
) -> LinearMap {
    if is_half_float(format) || modifier != 0 {
        return LinearMap::None;
    }

    if exporter == "udmabuf" && !software_flow {
        LinearMap::Udmabuf
    } else if cpu_fallback && !is_yuv {
        LinearMap::CpuFallback
    } else {
        LinearMap::None
    }
}

pub(super) fn inspect_dmabuf(
    fd: &mut File,
    modifier: u64,
    end: u64,
) -> Result<Result<String, &'static str>, Error> {
    let exporter = match dmabuf::exporter_name(fd.as_fd()) {
        Ok(name) => name,
        Err(_) if dmabuf::export_sync_file(fd.as_fd(), dmabuf::Access::Read).is_ok() => {
            "unknown".into()
        }
        Err(_) => return Ok(Err("descriptor is not an importable dma-buf")),
    };

    let Ok(size) = fd.seek(SeekFrom::End(0)) else {
        return Ok(Err("cannot query dma-buf size"));
    };

    if modifier == 0 && end > size {
        return Err(Error::OutOfBounds);
    }

    Ok(Ok(exporter))
}

pub(super) fn map_linear_plane(
    fd: &File,
    format: &[u8; 4],
    (exporter, modifier, end): (&str, u64, u64),
    (software_flow, cpu_fallback, is_yuv): (bool, bool, bool),
) -> Result<Result<Option<Mapping>, &'static str>, Error> {
    match linear_map_mode(
        format,
        exporter,
        modifier,
        software_flow,
        cpu_fallback,
        is_yuv,
    ) {
        LinearMap::Udmabuf => {
            let length = usize::try_from(end).map_err(|_| Error::OutOfBounds)?;
            match dmabuf::map_system_memory(fd.as_fd(), length) {
                Ok(mapping) => Ok(Ok(Some(mapping))),
                Err(_) if is_yuv => Ok(Ok(None)),
                Err(_) => Ok(Err("cannot map system-memory dma-buf")),
            }
        }
        LinearMap::CpuFallback => {
            let length = usize::try_from(end).map_err(|_| Error::OutOfBounds)?;
            Ok(Ok(Mapping::new(fd, length).ok()))
        }
        LinearMap::None => Ok(Ok(None)),
    }
}
