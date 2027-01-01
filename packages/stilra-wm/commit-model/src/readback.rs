//! A sync file wakes the event loop. Only the Vulkan host fence makes the pixels readable.
use std::{io, rc::Rc};
use stilra_sys::{
    event::{Poll, Timer},
    time::monotonic_ns,
};
use stilra_sys_dmabuf::dmabuf::sync_file_ready;
use stilra_sys_vulkan_device::Device;
use stilra_sys_vulkan_import::external::{Copy, HostBuffer};

/// Epoll token of fence and readback wakes.
pub const TOKEN: u64 = u64::MAX - 1;

const RETRY_NS: u64 = 1_000_000;

pub struct Readback {
    copy: Copy,
    wake: Wake,
}

impl Readback {
    pub fn watch(copy: Copy, poll: &Poll) -> io::Result<Self> {
        poll.watch(copy.completion(), TOKEN)?;
        Ok(Self {
            copy,
            wake: Wake::SyncFile,
        })
    }

    #[inline]
    pub fn ready(&mut self, poll: &Poll, retry: &mut Retry) -> io::Result<bool> {
        self.wake.check(
            monotonic_ns(),
            || sync_file_ready(self.copy.completion()),
            || poll.unwatch(self.copy.completion()),
            || self.copy.pixels().map(|pixels| pixels.is_some()),
            |at| retry.arm(poll, at),
        )
    }

    pub fn device(&self) -> &Rc<Device> {
        self.copy.device()
    }

    pub fn pixels(&self) -> io::Result<Option<&[u8]>> {
        self.copy.pixels()
    }

    pub fn stride(&self) -> usize {
        self.copy.stride()
    }

    pub fn recycle(self) -> Option<HostBuffer> {
        self.copy.recycle()
    }
}

enum Wake {
    SyncFile,
    Host(u64),
    Complete,
}

impl Wake {
    fn check(
        &mut self,
        now: u64,
        sync_ready: impl FnOnce() -> io::Result<bool>,
        unwatch: impl FnOnce() -> io::Result<()>,
        host_ready: impl FnOnce() -> io::Result<bool>,
        arm: impl FnOnce(u64) -> io::Result<()>,
    ) -> io::Result<bool> {
        match *self {
            Self::SyncFile => {
                if !sync_ready()? {
                    return Ok(false);
                }

                unwatch()?;
            }
            Self::Host(at) if now < at => {
                arm(at)?;
                return Ok(false);
            }
            Self::Host(_) => {}
            Self::Complete => return Ok(true),
        }

        if host_ready()? {
            *self = Self::Complete;
            return Ok(true);
        }

        let at = now.saturating_add(RETRY_NS);
        *self = Self::Host(at);
        arm(at)?;
        Ok(false)
    }
}

/// One coalesced one-shot timer for all copies between sync and host readiness.
#[derive(Default)]
pub struct Retry {
    timer: Option<Timer>,
    at: Option<u64>,
}

impl Retry {
    fn arm(&mut self, poll: &Poll, at: u64) -> io::Result<()> {
        if self.at.is_some_and(|earlier| earlier <= at) {
            return Ok(());
        }
        let timer = match &self.timer {
            Some(timer) => timer,
            None => self.timer.insert(Timer::registered(poll, TOKEN)?),
        };
        timer.set_at(at)?;
        self.at = Some(at);
        Ok(())
    }

    #[inline]
    pub fn drain(&mut self) {
        let Some(timer) = &self.timer else { return };
        match timer.expired() {
            Ok(true) => self.at = None,
            Ok(false) => {}
            Err(error) => {
                stilra_log::warn!("dmabuf", "read host retry timer: {error}");
                self.timer = None;
                self.at = None;
            }
        }
    }
}

#[cfg(test)]
#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn early_sync_readiness_unwatches_the_fd_and_retries_the_host_fence_once_due() {
    use std::{io::Write, os::fd::AsFd};

    let (reader, mut writer) = io::pipe().unwrap();
    let poll = Poll::new().unwrap();
    poll.watch(reader.as_fd(), TOKEN).unwrap();
    let mut wake = Wake::SyncFile;
    assert!(
        !wake
            .check(
                0,
                || sync_file_ready(reader.as_fd()),
                || panic!("pending sync file unwatched"),
                || panic!("host polled before sync readiness"),
                |_| panic!("sync file should wake the loop"),
            )
            .unwrap()
    );

    writer.write_all(&[1]).unwrap();
    assert_eq!(poll.try_wait().unwrap(), Some(TOKEN));
    let mut timer = None;
    let mut record = |at| {
        timer = Some(at);
        Ok(())
    };
    assert!(
        !wake
            .check(
                0,
                || sync_file_ready(reader.as_fd()),
                || poll.unwatch(reader.as_fd()),
                || Ok(false),
                &mut record,
            )
            .unwrap()
    );
    assert_eq!(
        poll.try_wait().unwrap(),
        None,
        "a readable sync file must not spin epoll"
    );
    assert!(
        !wake
            .check(
                RETRY_NS - 1,
                || panic!("sync file checked twice"),
                || panic!("sync file unwatched twice"),
                || panic!("host retry before its deadline"),
                &mut record,
            )
            .unwrap()
    );
    assert_eq!(timer, Some(RETRY_NS));

    let mut failed = Wake::Host(RETRY_NS);
    let error = failed
        .check(
            RETRY_NS,
            || unreachable!(),
            || unreachable!(),
            || Err(io::Error::other("Vulkan host fence failed")),
            |_| panic!("failed host copy rearmed"),
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "Vulkan host fence failed");
    assert!(
        wake.check(
            RETRY_NS,
            || unreachable!(),
            || unreachable!(),
            || Ok(true),
            |_| panic!("completed host copy rearmed"),
        )
        .unwrap()
    );
}
