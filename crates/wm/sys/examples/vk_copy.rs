#![expect(
    unsafe_code,
    reason = "The example reads the system clock through its C ABI."
)]

//! Run with VK_LOADER_LAYERS_DISABLE=*; pass "cpu" for lavapipe or a render node.
use std::io::{Error, Result};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::time::Instant;
use wm_sys::{
    dmabuf::Udmabuf,
    event::{Poll, Timer},
    memory::OutputMemory,
    vk::{Device, Format, external::Plane},
};

fn cpu_ms() -> Result<f64> {
    #[repr(C)]
    struct Timespec {
        seconds: i64,
        nanos: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
    }
    let mut time = Timespec {
        seconds: 0,
        nanos: 0,
    };
    // SAFETY: Linux CLOCK_PROCESS_CPUTIME_ID writes one timespec to live aligned storage.
    if unsafe { clock_gettime(2, &mut time) } != 0 {
        return Err(Error::last_os_error());
    }
    Ok(time.seconds as f64 * 1000. + time.nanos as f64 / 1e6)
}

fn main() -> Result<()> {
    let arg = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/dev/dri/renderD128".into());
    let dev = std::rc::Rc::new(Device::open(if arg == "cpu" {
        0
    } else {
        std::fs::metadata(arg)?.rdev()
    })?);
    let (width, height) = (5120, 1440);
    let len = width as usize * height as usize * 4;
    let (mut backing, file) = OutputMemory::wayland_pool(len)?;
    backing.copy(0, &vec![0xb7; len])?;
    let fd = Udmabuf::open()?.create(file.as_fd(), 0, len as u64)?;
    let plane = Plane {
        fd: fd.as_fd(),
        offset: 0,
        stride: width * 4,
    };
    let poll = Poll::new()?;
    let deadline = Timer::new()?;
    poll.watch(deadline.as_fd(), 2)?;
    deadline.set(5_000_000_000)?;
    let cpu = cpu_ms()?;
    let start = Instant::now();
    let copy = dev.copy_dmabuf(width, height, Format::AR24, 0, &[plane])?;
    poll.watch(copy.completion(), 1)?;
    if poll.wait()? != 1 {
        return Err(Error::other("copy timeout"));
    }
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    let used = cpu_ms()? - cpu;
    let pixels = copy
        .pixels()?
        .ok_or_else(|| Error::other("pending after signal"))?;
    assert_eq!(pixels.len(), len);
    assert!(pixels.iter().all(|&b| b == 0xb7));
    println!(
        "{} 5120x1440 AR24 copy {elapsed:.3} ms, process CPU {used:.3} ms",
        dev.name()
    );
    Ok(())
}
