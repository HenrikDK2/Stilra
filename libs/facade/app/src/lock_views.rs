//! Per-output session lock roles and retained paint targets.
use crate::{OutputMemory, wl::*};
use lock::{ExtSessionLockManagerV1, ExtSessionLockSurfaceV1, ExtSessionLockV1, LockSurfaceData};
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
    #[cfg(feature = "ui")]
    damage: Option<stilra_ui::Rect>,
}

/// Request the lock and maintain one screen and paint target per output.
///
/// ```no_run
/// use stilra_app::{LockViews, lock_views, wl};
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
            + Dispatch<WlCompositor, ()>,
    {
        let manager = globals.bind(queue, 1)?;
        let compositor = globals.bind(queue, 4)?;
        let shm = globals.bind(queue, 1)?;
        let outputs = Outputs::new(globals, queue);
        let lock = SessionLock::request(&manager, queue);
        let mut views = Self {
            screens: BTreeMap::new(),
            lock: Some(lock),
            outputs,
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
                #[cfg(feature = "ui")]
                damage: None,
            });

            if self.native_scale && screen.target.scale() != Scale::from_integer(output.scale()) {
                screen.target.set_integer_scale(output.scale());
                screen.invalidate();
            }
        }
    }
}

impl<D, V> LockViews<D, V> {
    pub fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    pub fn remove(&mut self, id: OutputId) {
        self.screens.remove(&id);
    }

    pub fn configure(&mut self, id: OutputId, size: Size) {
        if let Some(screen) = self.screens.get_mut(&id)
            && screen.size != size
        {
            screen.size = size;
            screen.invalidate();
        }
    }

    pub fn invalidate(&mut self) {
        for screen in self.screens.values_mut() {
            screen.invalidate();
        }
    }

    #[cfg(feature = "ui")]
    pub fn invalidate_rect(&mut self, output: OutputId, rect: stilra_ui::Rect) {
        if let Some(screen) = self.screens.get_mut(&output) {
            screen.invalidate_rect(rect);
        }
    }

    /// Damage a logical rectangle on each output, using its configured size.
    #[cfg(feature = "ui")]
    pub fn invalidate_regions(&mut self, mut region: impl FnMut(Size) -> stilra_ui::Rect) {
        for screen in self.screens.values_mut() {
            screen.invalidate_rect(region(screen.size));
        }
    }

    /// Whether a configured output can paint its pending damage.
    pub fn needs_paint(&self, paced: bool) -> bool {
        self.screens
            .values()
            .any(|screen| screen.needs_paint(paced))
    }

    /// Whether the compositor has shown every output's last commit (its frame callback came
    /// back).
    pub fn presented(&self) -> bool {
        self.screens.values().all(|screen| screen.target.ready())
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
                slot.present_with(damage, paced, |_| {});
                screen.dirty = false;
                count += 1;
            }
        }

        Ok(count)
    }
}

impl<V> Screen<V> {
    fn needs_paint(&self, paced: bool) -> bool {
        self.dirty && !self.size.is_empty() && (!paced || self.target.ready())
    }

    #[cfg(feature = "ui")]
    fn invalidate_rect(&mut self, rect: stilra_ui::Rect) {
        if !self.dirty {
            self.damage = Some(rect);
        } else if let Some(damage) = &mut self.damage {
            *damage = damage.union(rect);
        }

        self.dirty = true;
    }

    fn invalidate(&mut self) {
        self.dirty = true;

        #[cfg(feature = "ui")]
        {
            self.damage = None;
        }
    }
}
