//! Per-output session lock roles and retained paint targets.
mod content;
mod damage;

use crate::{OutputMemory, wl::*};
use content::Primary;
pub use content::{LockViewsOutputs, PrimaryHandler};
use lock::{ExtSessionLockManagerV1, ExtSessionLockSurfaceV1, ExtSessionLockV1, LockSurfaceData};
use panel_protocol::monitors::wm_monitors_v1::WmMonitorsV1;
use std::{collections::BTreeMap, ops::Range, sync::Arc};
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer, wl_callback::WlCallback, wl_compositor::WlCompositor,
        wl_output::WlOutput, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_surface::WlSurface,
    },
};

/// Wire lock and output events to the view owner and notify the application
/// when the compositor grants or finishes its lock.
#[macro_export]
macro_rules! lock_views {
    ($state:ty, $field:ident, $locked:ident, $finished:ident) => {
        $crate::wl::delegate_core!($state);
        $crate::wl::delegate_outputs!($state);
        $crate::wl::delegate_session_lock!($state);
        $crate::wl::wayland_client::delegate_dispatch!($state:
            [$crate::wl::panel_protocol::monitors::wm_monitors_v1::WmMonitorsV1: ()]
                => $crate::LockViewsOutputs);
        impl $crate::wl::OutputHandler for $state {
            fn outputs(&mut self) -> &mut $crate::wl::Outputs {
                self.$field.outputs()
            }
            fn output_changed(&mut self, id: u32) {
                self.$field.changed(id);
            }
            fn output_removed(&mut self, id: u32) {
                self.$field.remove(id);
            }
        }
        impl $crate::wl::LockHandler for $state {
            type Key = u32;
            fn lock_locked(&mut self) {
                self.$field.locked();
                self.$locked();
            }
            fn lock_finished(&mut self) {
                self.$field.finished();
                self.$finished();
            }
            fn lock_configure(&mut self, id: u32, size: $crate::Size) {
                self.$field.configure(id, size);
            }
        }
        impl $crate::PrimaryHandler for $state {
            fn primary_changed(&mut self, name: String) {
                self.$field.set_primary(name);
            }
        }
    };
}

#[cfg(feature = "ui")]
type PaintHistory = Option<stilra_ui::Rect>;
#[cfg(not(feature = "ui"))]
type PaintHistory = ();

struct Screen<V> {
    role: LockSurface,
    target: BufferedSurface<PaintHistory>,
    model: V,
    size: Size,
    dirty: bool,
    paced_commit: bool,
    #[cfg(feature = "ui")]
    damage: Option<stilra_ui::Rect>,
}

/// Request the lock and maintain one screen and paint target per output. One output, the user's
/// primary one, shows the content ([`Self::content`]); the others only cover the desktop.
///
/// ```no_run
/// use stilra_app_surfaces::{LockViews, lock_views, wl};
/// struct State { screens: LockViews<State, ()> }
/// impl State {
///     fn granted(&mut self) {}
///     fn finished(&mut self) {}
/// }
/// lock_views!(State, screens, granted, finished);
/// let (source, globals) = wl::Source::<State>::connect()?;
/// let state = State { screens: LockViews::request(&globals, &source.handle())? };
/// # Ok::<(), wl::Error>(())
/// ```
pub struct LockViews<D, V> {
    screens: BTreeMap<OutputId, Screen<V>>,
    lock: Option<SessionLock>,
    outputs: Outputs,
    primary: Primary,
    content: Option<OutputId>,
    compositor: WlCompositor,
    shm: WlShm,
    queue: QueueHandle<D>,
    locked: bool,
    native_scale: bool,
}

impl<D, V: Default> LockViews<D, V>
where
    D: LockHandler<Key = OutputId>
        + Dispatch<WlSurface, ()>
        + Dispatch<ExtSessionLockSurfaceV1, LockSurfaceData<OutputId>>,
{
    pub fn request(globals: &Globals, queue: &QueueHandle<D>) -> Result<Self, Error>
    where
        D: Dispatch<ExtSessionLockManagerV1, ()>
            + Dispatch<ExtSessionLockV1, ()>
            + Dispatch<WlOutput, OutputId>
            + Dispatch<WlShm, ()>
            + Dispatch<WlCompositor, ()>
            + Dispatch<WmMonitorsV1, ()>
            + 'static,
    {
        // Asked before the lock, so that the answer is here before the first frame.
        let primary = Primary::ask(globals, queue);
        let manager = globals.bind(queue, 1)?;
        let compositor = globals.bind(queue, 4)?;
        let shm = globals.bind(queue, 1)?;
        let outputs = Outputs::new(globals, queue);
        let lock = SessionLock::request(&manager, queue);
        let mut views = Self {
            screens: BTreeMap::new(),
            lock: Some(lock),
            outputs,
            primary,
            content: None,
            compositor,
            shm,
            queue: queue.clone(),
            locked: false,
            native_scale: false,
        };

        let ids: Vec<_> = views.outputs.iter().map(Output::id).collect();
        for id in ids {
            views.changed(id);
        }

        Ok(views)
    }

    /// Draw native-resolution buffers while keeping configure and input in logical pixels.
    pub fn native_scale(mut self) -> Self {
        self.native_scale = true;
        self
    }

    pub fn changed(&mut self, id: OutputId) {
        if let (Some(lock), Some(output)) = (&self.lock, self.outputs.get(id)) {
            let screen = self.screens.entry(id).or_insert_with(|| Screen {
                role: lock.surface(&self.compositor, output.wl_output(), &self.queue, id),
                target: BufferedSurface::builder().build(),
                model: V::default(),
                size: Size::default(),
                dirty: true,
                paced_commit: false,
                #[cfg(feature = "ui")]
                damage: None,
            });

            if self.native_scale && screen.target.scale() != Scale::from_integer(output.scale()) {
                screen.target.set_integer_scale(output.scale());
                screen.invalidate();
            }
        }

        self.settle_content();
    }
}

impl<D, V> LockViews<D, V> {
    pub fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    pub fn remove(&mut self, id: OutputId) {
        self.screens.remove(&id);
        self.settle_content();
    }

    pub fn configure(&mut self, id: OutputId, size: Size) {
        if let Some(screen) = self.screens.get_mut(&id)
            && screen.size != size
        {
            screen.size = size;
            screen.paced_commit = false;
            screen.invalidate();
            self.settle_content();
        }
    }

    /// Whether every output returned the callback for its latest paced commit.
    /// This is a scheduling signal. It cannot certify physical presentation.
    pub fn presented(&self) -> bool {
        callbacks_complete(
            self.screens
                .values()
                .map(|screen| (screen.paced_commit, screen.target.ready())),
        )
    }

    pub fn locked(&mut self) {
        self.locked = true;
    }

    pub fn finished(&mut self) {
        self.locked = false;
        self.screens.clear();
        self.lock.take();
    }

    /// Call after authorization. The caller flushes the request before exiting.
    pub fn unlock(&mut self) -> bool {
        if self.locked
            && let Some(lock) = self.lock.take()
        {
            lock.unlock();
            self.locked = false;
            return true;
        }

        false
    }

    pub fn surface(&self, id: OutputId) -> Option<&WlSurface> {
        self.screens.get(&id).map(|screen| screen.role.surface())
    }

    /// Resolve a seat focus surface to its lock output.
    pub fn hit(&self, surface: &WlSurface) -> Option<OutputId> {
        self.screens
            .iter()
            .find_map(|(&id, screen)| (screen.role.surface() == surface).then_some(id))
    }

    /// Configured dimensions for hit testing on an output.
    pub fn size(&self, id: OutputId) -> Option<Size> {
        self.screens.get(&id).map(|screen| screen.size)
    }

    /// Retained view state for hit testing the last committed output frame.
    pub fn view(&self, id: OutputId) -> Option<&V> {
        self.screens.get(&id).map(|screen| &screen.model)
    }
}

impl<D, V> LockViews<D, V>
where
    D: Dispatch<WlBuffer, Arc<BufferData>>
        + Dispatch<WlShmPool, ()>
        + Dispatch<WlCallback, FrameTicket>
        + 'static,
{
    /// Paint configured dirty outputs with available slots. Return the number committed.
    pub fn paint(
        &mut self,
        mut draw: impl FnMut(OutputId, &mut V, Size, &mut OutputMemory),
    ) -> Result<usize, Error> {
        self.paint_scaled(|id, view, size, _, memory| draw(id, view, size, memory))
    }

    /// Like `paint`, with the buffer's scale supplied to the painter.
    pub fn paint_scaled(
        &mut self,
        draw: impl FnMut(OutputId, &mut V, Size, Scale, &mut OutputMemory),
    ) -> Result<usize, Error> {
        self.paint_scaled_paced(false, draw)
    }

    /// While paced, wait for the output's frame callback before painting again.
    pub fn paint_scaled_paced(
        &mut self,
        paced: bool,
        mut draw: impl FnMut(OutputId, &mut V, Size, Scale, &mut OutputMemory),
    ) -> Result<usize, Error> {
        self.paint_rows(paced, |id, view, size, scale, memory, _| {
            draw(id, view, size, scale, memory);
        })
    }

    /// While paced, wait for the output's frame callback before painting again.
    /// The painter receives the logical rows needed to repair the acquired slot,
    /// or `None` when the entire slot must be drawn.
    pub fn paint_rows(
        &mut self,
        paced: bool,
        mut draw: impl FnMut(OutputId, &mut V, Size, Scale, &mut OutputMemory, Option<Range<i32>>),
    ) -> Result<usize, Error> {
        let mut count = 0;

        for (&id, screen) in &mut self.screens {
            if !screen.needs_paint(paced) {
                continue;
            }

            let scale = screen.target.scale();

            if let Some(mut slot) =
                screen
                    .target
                    .acquire(screen.role.surface(), screen.size, &self.shm, &self.queue)?
            {
                #[cfg(feature = "ui")]
                let change = screen.damage.take();
                let damage = SurfaceDamage::Full;
                #[cfg(feature = "ui")]
                let damage = change.map_or(damage, |rect| crate::named::buffer_damage(rect, scale));
                #[cfg(feature = "ui")]
                slot.update_history(|history| {
                    *history = history
                        .take()
                        .zip(change)
                        .map(|(old, rect)| old.union(rect));
                });
                #[cfg(not(feature = "ui"))]
                let (memory, rows) = (slot.pixels().0, None);

                #[cfg(feature = "ui")]
                let (memory, rows) = {
                    let (memory, history) = slot.pixels();
                    let rows = history
                        .replace(stilra_ui::Rect::default())
                        .map(|rect| rect.y..rect.bottom());
                    (memory, rows)
                };

                draw(id, &mut screen.model, screen.size, scale, memory, rows);
                crate::profiling::first_commit();
                slot.present_with(damage, paced, |_| {});
                screen.paced_commit = paced;
                screen.dirty = false;
                count += 1;
            }
        }

        Ok(count)
    }
}

#[test]
fn callback_requires_a_paced_commit_on_every_output() {
    assert!(!callbacks_complete([]));
    assert!(!callbacks_complete([(false, true)]));
    assert!(!callbacks_complete([(true, true), (true, false)]));
    assert!(callbacks_complete([(true, true)]));
}

fn callbacks_complete(outputs: impl IntoIterator<Item = (bool, bool)>) -> bool {
    let mut outputs = outputs.into_iter().peekable();
    outputs.peek().is_some() && outputs.all(|(paced, ready)| paced && ready)
}
