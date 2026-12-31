#![expect(
    unsafe_code,
    reason = "The example reads the system clock through its C ABI."
)]

//! Run with VK_LOADER_LAYERS_DISABLE=*; pass "cpu" for lavapipe or a render node.
//! Times one 5120x1440 AR24 dma-buf copy and checks the copied pixels.
use std::io::{Error, Result};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::time::Instant;
use stilra_sys::{
    event::{Poll, Timer},
    memory::OutputMemory,
};
use stilra_sys_dmabuf::dmabuf::Udmabuf;

use stilra_sys_vulkan::vk::external::DmabufCopy;
use stilra_sys_vulkan::vk::{Device, Format, external::Plane};

/// `CLOCK_PROCESS_CPUTIME_ID` from `<time.h>`.
const CLOCK_PROCESS_CPUTIME_ID: i32 = 2;

/// Poll token of the copy completion fd.
const COPY_TOKEN: u64 = 1;

/// Poll token of the timeout timer.
const DEADLINE_TOKEN: u64 = 2;

/// Copy timeout: 5 s in nanoseconds.
const DEADLINE_NS: u64 = 5_000_000_000;

/// Byte filling every source pixel, checked in the copy.
const FILL_BYTE: u8 = 0xb7;

/// CPU time used by this process so far, in milliseconds.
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
    if unsafe { clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &mut time) } != 0 {
        return Err(Error::last_os_error());
    }

    Ok(time.seconds as f64 * 1000. + time.nanos as f64 / 1e6)
}

fn main() -> Result<()> {
    let arg = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/dev/dri/renderD128".into());
    let render_node = if arg == "cpu" {
        0
    } else {
        std::fs::metadata(arg)?.rdev()
    };
    let dev = std::rc::Rc::new(Device::open(render_node)?);

    let (width, height) = (5120, 1440);
    let len = width as usize * height as usize * 4;
    let (mut backing, file) = OutputMemory::wayland_pool(len)?;
    backing.copy(0, &vec![FILL_BYTE; len])?;
    let fd = Udmabuf::open()?.create(file.as_fd(), 0, len as u64)?;
    let plane = Plane {
        fd: fd.as_fd(),
        offset: 0,
        stride: width * 4,
    };

    let poll = Poll::new()?;
    let deadline = Timer::new()?;
    poll.watch(deadline.as_fd(), DEADLINE_TOKEN)?;
    deadline.set(DEADLINE_NS)?;

    let cpu = cpu_ms()?;
    let start = Instant::now();
    let copy = dev.copy_dmabuf(width, height, Format::AR24, 0, &[plane])?;
    poll.watch(copy.completion(), COPY_TOKEN)?;

    if poll.wait()? != COPY_TOKEN {
        return Err(Error::other("copy timeout"));
    }

    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    let used = cpu_ms()? - cpu;

    let pixels = copy
        .pixels()?
        .ok_or_else(|| Error::other("pending after signal"))?;
    assert_eq!(pixels.len(), len);
    assert!(pixels.iter().all(|&byte| byte == FILL_BYTE));
    println!(
        "{} 5120x1440 AR24 copy {elapsed:.3} ms, process CPU {used:.3} ms",
        dev.name()
    );

    Ok(())
}
