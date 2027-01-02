//! Shm commits the GPU copies straight from the client's own pages.
//!
//! A commit that qualifies is not copied when it applies: the surface holds the
//! `wl_buffer` (`Pending`) and the next frame records one GPU copy of the damage
//! from the buffer's udmabuf import into the surface texture. The buffer is released
//! when that frame completes, with the client dma-bufs (`Release::retire_shm`).
//!
//! What clients can make the compositor pin is bounded (`LIMITS`): bytes and imports
//! per client and overall, imports started per second, and per buffer the kernel's
//! udmabuf size limit. A buffer is imported on its second commit, so one that is
//! used once costs nothing, and only where its pool already holds every page
//! (`shm_dmabuf::populated`). Anything refused copies on the CPU as before, per
//! buffer. Imports are cached per `wl_buffer` and dropped, with their pin, when it
//! is destroyed or when a client within its reserved share needs the room.
//!
//! A held buffer never waits for a frame that does not come: after `DEADLINE_NS`
//! its damage is copied on the CPU and it is released. Anything that reads or
//! replaces the texture's pending commits copies or drops the hold first.
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Result;
use stilra_sys::event::Timer;
use stilra_sys_dmabuf::shm_dmabuf::Pending;
use stilra_sys_vulkan_canvas::{Canvas, ShmSource, Uploads};
use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wm_commit_model::direct::DirectPresent;
use wm_core_api::layout::Rect;
use wm_gpu::area;

mod entry;
mod failure;
mod idle;
mod imports;
mod recording;
use idle::IdleScratch;
use imports::Imports;
mod miss;
pub use miss::Miss;
#[cfg(test)]
mod tests;

/// Poll token of the timer that hands overdue holds to the CPU copy.
pub const TOKEN: u64 = (1 << 57) + 19;
/// How long a held buffer waits for the frame that copies it.
const DEADLINE_NS: u64 = 250_000_000;
/// Damage rects of one hold before they merge into their bounding rect.
const DAMAGE_LIMIT: usize = 32;

/// A client buffer and the import the frame copies from.
pub struct Held {
    attachment: DirectPresent,
    source: ShmSource,
    /// Byte offset of the buffer's first pixel in `source`.
    offset: usize,
    stride: usize,
    /// An incompatible GPU copy goes to the CPU when the deadline fires.
    cpu_only: bool,
}

impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        self.attachment.buffer() == other.attachment.buffer()
    }
}

#[derive(Default)]
pub struct Holds {
    imports: Imports,
    pending: HashMap<u32, Pending<Held, Rect>>,
    /// Buffers the frame being recorded copies from.
    copied: Vec<DirectPresent>,
    /// Emptied damage lists of recorded holds, reused by the next ones.
    spare: Vec<Vec<Rect>>,
    idle: RefCell<IdleScratch>,
    timer: Option<Timer>,
    armed: bool,
}

impl Holds {
    pub fn hold(
        &mut self,
        id: u32,
        held: Held,
        damage: impl IntoIterator<Item = Rect>,
        bounds: Rect,
        now: u64,
    ) {
        self.imports
            .touch_surface(&held.attachment.buffer().id(), id, now);
        let spare = &mut self.spare;
        let pending = self.pending.entry(id).or_insert_with(|| {
            let mut pending = Pending::default();
            *pending.damage_mut() = spare.pop().unwrap_or_default();
            pending
        });

        // A replaced buffer is released unread: the new one holds the whole image.
        drop(pending.commit(held, damage, now));

        bound_damage(pending.damage_mut(), bounds);
    }

    /// Records the GPU copy of texture `id`'s held damage, after its staged commits:
    /// those are older than the hold.
    #[inline]
    pub fn record(&mut self, uploads: &mut Uploads<'_>, id: u32) -> Result<()> {
        let Some(pending) = self.pending.get_mut(&id) else {
            return Ok(());
        };
        if pending.held().is_some_and(|held| held.cpu_only) {
            return Ok(());
        }

        let result = recording::copy(
            pending,
            |held, rect, overlap| {
                if overlap {
                    uploads.order_upload_writes();
                }

                uploads.write_shm(id, area(rect), &held.source, held.offset, held.stride)
            },
            |held| self.copied.push(held.attachment.clone()),
            |held| held.cpu_only = true,
        );
        let cpu_only = pending.held().is_some_and(|held| held.cpu_only);
        if !pending.is_held() {
            self.spare.push(std::mem::take(pending.damage_mut()));
            self.pending.remove(&id);
        }

        if cpu_only {
            // The incompatible hold is already due. Other surfaces finish this frame.
            self.armed = false;
            self.sync_timer();
        }
        result
    }

    /// Bounding box of texture `id`'s held damage.
    #[inline]
    pub fn bounds(&mut self, id: u32) -> Option<Rect> {
        let damage = self.pending.get_mut(&id)?.damage_mut();
        damage.iter().copied().reduce(Rect::union)
    }

    #[inline]
    pub fn holds(&self, id: u32) -> bool {
        self.pending.contains_key(&id)
    }

    /// Copies texture `id`'s held damage into staging on the CPU and releases the buffer.
    pub fn flush(&mut self, canvas: &mut Canvas, id: u32) -> Result<()> {
        let Some(pending) = self.pending.get_mut(&id) else {
            return Ok(());
        };
        let Some(copy) = pending.take() else {
            return Ok(());
        };

        let now = stilra_sys::time::monotonic_ns();
        let result = finish_cpu_copy(pending, copy, now, |held, damage| {
            copy_on_cpu(canvas, id, held, damage)
        });
        if !pending.is_held() {
            self.pending.remove(&id);
        }
        result
    }

    /// Flushes the holds that waited `DEADLINE_NS` for a frame; returns their textures
    /// and whether any hold was due (including failed holds that may have faulted a client).
    pub fn expire(&mut self, canvas: &mut Canvas, now: u64) -> (Vec<Expired>, bool) {
        let mut flushed = Vec::new();
        let mut any_expired = false;

        self.pending
            .retain(|id, hold| match hold.expired(now, DEADLINE_NS) {
                Some(copy) => {
                    any_expired = true;
                    match finish_cpu_copy(hold, copy, now, |held, damage| {
                        copy_on_cpu(canvas, *id, held, damage)
                    }) {
                        Ok(()) => flushed.push(Expired::Staged(*id)),
                        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {
                            if let Some((held, _)) = hold.take() {
                                flushed.push(Expired::Incompatible(*id, held.attachment));
                            }
                        }
                        Err(error) => {
                            stilra_log::warn!("renderer", surface = id, "expire SHM hold: {error}")
                        }
                    }
                    hold.is_held()
                }
                None => hold.is_held(),
            });

        (flushed, any_expired)
    }

    /// `buffer` was destroyed: its held damage is copied, its import and pin dropped.
    pub fn forget_buffer(&mut self, canvas: &mut Canvas, buffer: &ObjectId) {
        let held = |hold: &Pending<Held, Rect>| {
            hold.held()
                .is_some_and(|held| held.attachment.buffer().id() == *buffer)
        };

        let ids: Vec<u32> = self
            .pending
            .iter()
            .filter(|(_, hold)| held(hold))
            .map(|(id, _)| *id)
            .collect();

        for id in ids {
            if let Err(error) = self.flush(canvas, id) {
                stilra_log::warn!(
                    "renderer",
                    surface = id,
                    "stage destroyed SHM buffer: {error}"
                );
            }
        }

        self.imports.forget(buffer);
    }

    /// Arms the deadline timer when holds are pending and the timer is not yet
    /// armed. Disarming is lazy: when the last hold is consumed by a frame, we
    /// leave the one-shot timer armed so active frames avoid a pair of
    /// `timerfd_settime` syscalls per frame; when it fires with nothing pending,
    /// `expire_shm_holds` consumes it and leaves `armed = false`.
    pub fn sync_timer(&mut self) {
        // PERF: lazy timer disarm (like `StagingIdle`) eliminates per-frame
        // `timerfd_settime` disarm/re-arm churn on continuous SHM commits.
        if self.armed {
            return;
        }

        let Some(oldest) = self.pending.values().filter_map(Pending::since_ns).min() else {
            return;
        };

        // Holds exist only with a timer (`Renderer::hold_shm`).
        let Some(timer) = &self.timer else {
            return;
        };

        let deadline = oldest.saturating_add(DEADLINE_NS).max(1);

        match timer.set_at(deadline) {
            Ok(()) => self.armed = true,
            Err(error) => stilra_log::warn!("renderer", "set SHM hold timer: {error}"),
        }
    }
}

pub enum Expired {
    Staged(u32),
    Incompatible(u32, DirectPresent),
}

/// Keeps a hold's damage list short: past `DAMAGE_LIMIT` rects it becomes their
/// bounding rect within `bounds`, so a client cannot grow one frame's copy list.
fn bound_damage(damage: &mut Vec<Rect>, bounds: Rect) {
    if damage.len() > DAMAGE_LIMIT
        && let Some(merged) = damage.iter().copied().reduce(Rect::union)
    {
        *damage = vec![merged.clip(bounds)];
    }
}

fn finish_cpu_copy<B: PartialEq>(
    pending: &mut Pending<B, Rect>,
    (buffer, damage): (B, Vec<Rect>),
    now: u64,
    stage: impl FnOnce(&B, &[Rect]) -> Result<()>,
) -> Result<()> {
    let result = stage(&buffer, &damage);
    if result
        .as_ref()
        .is_err_and(|error| error.kind() != std::io::ErrorKind::InvalidData)
    {
        drop(pending.commit(buffer, damage, now));
    }
    result
}

#[cfg(test)]
#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn failed_expiry_staging_retains_the_damage_until_it_can_be_copied() {
    let first = Rect::new(0, 0, 3, 5);
    let second = Rect::new(1, 2, 4, 6);
    let mut pending = Pending::default();
    drop(pending.commit(String::from("first"), [first], 0));
    let copy = pending.expired(DEADLINE_NS, DEADLINE_NS).unwrap();
    let result = finish_cpu_copy(&mut pending, copy, DEADLINE_NS, |buffer, damage| {
        assert_eq!(buffer, "first");
        assert_eq!(damage, [first]);
        Err(std::io::Error::from(std::io::ErrorKind::OutOfMemory))
    });

    assert!(result.is_err());
    assert!(pending.is_held());
    assert!(pending.expired(DEADLINE_NS + 1, DEADLINE_NS).is_none());
    assert_eq!(
        pending
            .commit("new".into(), [second], DEADLINE_NS + 1)
            .as_deref(),
        Some("first"),
    );
    let next = pending.expired(2 * DEADLINE_NS, DEADLINE_NS).unwrap();
    finish_cpu_copy(&mut pending, next, 2 * DEADLINE_NS, |buffer, damage| {
        assert_eq!(buffer, "new");
        assert_eq!(damage, [first, second]);
        Ok(())
    })
    .unwrap();
    assert!(!pending.is_held());
}

/// Copies `damage` of `held`'s buffer into the staging of texture `id`, as a commit
/// on the copy path does. An unreadable buffer is a client error.
fn copy_on_cpu(canvas: &mut Canvas, id: u32, held: &Held, damage: &[Rect]) -> Result<()> {
    let unreadable = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "unreadable held SHM buffer",
        )
    };
    let buffer = held.attachment.shm();
    let mapping = buffer.read_mapping().map_err(|error| {
        held.attachment.fault();
        std::io::Error::new(std::io::ErrorKind::InvalidData, error)
    })?;

    for rect in damage {
        let row = rect.w as usize * 4;
        let source = buffer.offset + rect.y as usize * buffer.stride + rect.x as usize * 4;
        let mut rows = canvas.commit_detach(id, row * rect.h as usize)?;
        let mut target = rows.target().expect("new detached staging");
        let copied = wm_buffer::shm::packed::copy_mapping(
            &mapping,
            &buffer.file,
            source,
            buffer.stride,
            row,
            target.bytes(),
        );
        drop(target);
        if !copied {
            canvas.commit_return(id, rows);
            held.attachment.fault();
            return Err(unreadable());
        }

        if let Err(rows) = canvas.commit_attach(id, area(*rect), rows) {
            canvas.commit_return(id, rows);
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "cannot stage held SHM damage on this texture",
            ));
        }
    }
    Ok(())
}
