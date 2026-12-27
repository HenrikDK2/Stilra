//! Frame pacing and buffer ownership have independent completion events.
use super::*;
use stilra_sys::event::{Poll, wait_readable};
use stilra_sys_display::drm::syncobj::Timeline;

impl Dispatch<wl_buffer::WlBuffer, Option<usize>> for Client {
    fn event(
        state: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        index: &Option<usize>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let (wl_buffer::Event::Release, Some(index)) = (event, index) {
            state.busy[*index] = false;
        }
    }
}

impl Client {
    fn free(&self, preferred: usize) -> Option<usize> {
        [preferred, 1 - preferred]
            .into_iter()
            .find(|&index| !self.busy[index])
    }

    pub(super) fn reserve(
        &mut self,
        preferred: usize,
        queue: &mut wayland_client::EventQueue<Self>,
    ) -> Result<usize> {
        loop {
            if let Some(index) = self.free(preferred) {
                self.busy[index] = true;
                return Ok(index);
            }

            queue.blocking_dispatch(self)?;
        }
    }
}

struct Fence {
    timeline: Timeline,
    object: timeline::WpLinuxDrmSyncobjTimelineV1,
    point: u64,
}

pub(super) struct Late {
    sync: sync_surface::WpLinuxDrmSyncobjSurfaceV1,
    acquire: Fence,
    // Signalling N implicitly signals all lower points on that timeline.
    // Different slots may complete out of order.
    release: [Fence; 2],
}

impl Late {
    pub(super) fn new(
        device: &SyncDevice,
        globals: &wayland_client::globals::GlobalList,
        queue: &QueueHandle<Client>,
        surface: &wl_surface::WlSurface,
    ) -> Result<Self> {
        let manager: syncobj::WpLinuxDrmSyncobjManagerV1 = globals.bind(queue, 1..=1, ())?;
        let fence = || -> Result<Fence> {
            let timeline = device.create()?;
            let object = manager.import_timeline(timeline.export()?.as_fd(), queue, ());
            Ok(Fence {
                timeline,
                object,
                point: 0,
            })
        };

        Ok(Self {
            sync: manager.get_surface(surface, queue, ()),
            acquire: fence()?,
            release: [fence()?, fence()?],
        })
    }

    pub(super) fn reserve(&mut self, preferred: usize, point: u64) -> Result<usize> {
        let index = available(
            self.release.each_ref().map(|f| (&f.timeline, f.point)),
            preferred,
        )?;
        let release = &mut self.release[index];
        release.point = point;
        self.acquire.point = point;
        let hi = (point >> 32) as u32;
        let lo = point as u32;
        self.sync.set_acquire_point(&self.acquire.object, hi, lo);
        self.sync.set_release_point(&release.object, hi, lo);

        Ok(index)
    }

    pub(super) fn signal(&self) -> Result<()> {
        Timer::sleep(Duration::from_millis(LATE_MS))?;
        self.acquire.timeline.signal(self.acquire.point)?;
        Ok(())
    }
}

fn available(slots: [(&Timeline, u64); 2], preferred: usize) -> Result<usize> {
    for index in [preferred, 1 - preferred] {
        let (timeline, point) = slots[index];

        if point == 0 || timeline.signaled(point)? {
            return Ok(index);
        }
    }

    let poll = Poll::new()?;
    let [(first, a), (second, b)] = slots;
    let _a = first.watch_point(a, &poll, 0)?;
    let _b = second.watch_point(b, &poll, 1)?;

    if !wait_readable(poll.as_fd(), Duration::from_secs(5))? {
        return Err("timed out waiting for a dma-buf release point".into());
    }

    let index = poll.wait()? as usize;
    let (timeline, point) = slots[index];

    if !timeline.signaled(point)? {
        return Err("unexpected dma-buf release wake".into());
    }

    Ok(index)
}

#[test]
fn callbacks_never_release_busy_storage() {
    let mut client = Client {
        busy: [true, true],
        ..Default::default()
    };

    for n in 0..6 {
        client.done = true;
        assert_eq!(client.free(n % 2), None);
        client.done = false;
    }

    client.busy[1] = false;
    assert_eq!(client.free(0), Some(1));
}

#[test]
fn later_release_cannot_free_the_other_slot() {
    let Some(device) = SyncDevice::open() else {
        return;
    };

    let first = device.create().unwrap();
    let second = device.create().unwrap();
    let point = 1u64 << 32;
    second.signal(point + 1).unwrap();
    let slots = [(&first, point), (&second, point + 1)];
    assert_eq!(available(slots, 0).unwrap(), 1);
    first.signal(point).unwrap();
    assert_eq!(available(slots, 0).unwrap(), 0);
}
