//! Seat input: pointer and keyboard with keymap decoding and key repeat.
//!
//! An app declares what it wants with [`Seat::builder`], implements
//! [`SeatHandler`] and routes the protocol objects with
//! [`delegate_seat!`](crate::delegate_seat). It then receives
//! [`PointerEvent`]s and [`KeyEvent`]s for the surface under focus.
//!
//! Key repeat uses no timer of its own: the app polls
//! [`Seat::next_repeat`] with its [`Deadline`](crate::Deadline) and calls
//! [`dispatch_repeats`] when it fires. Events allocate nothing.
//!
//! ```no_run
//! use stilra_wlclient::wayland_client::protocol::{wl_seat::WlSeat, wl_surface::WlSurface};
//! use stilra_wlclient::{KeyEvent, PointerEvent, Seat, SeatHandler, Source};
//!
//! #[derive(Default)]
//! struct App {
//!     seat: Seat<u32>,
//!     clicks: u32,
//! }
//!
//! impl SeatHandler for App {
//!     type Key = u32;
//!
//!     fn seat(&mut self) -> &mut Seat<u32> {
//!         &mut self.seat
//!     }
//!
//!     fn focus_key(&self, _surface: &WlSurface) -> Option<u32> {
//!         Some(0) // map the surface to the app's own window id
//!     }
//!
//!     fn pointer_event(&mut self, _window: u32, event: PointerEvent) {
//!         if let PointerEvent::Button { pressed: true, .. } = event {
//!             self.clicks += 1;
//!         }
//!     }
//!
//!     fn key_event(&mut self, _window: u32, event: KeyEvent) {
//!         println!("typed {:?}", event.text);
//!     }
//! }
//!
//! stilra_wlclient::delegate_core!(App);
//! stilra_wlclient::delegate_registry!(App);
//! stilra_wlclient::delegate_seat!(App);
//!
//! # fn main() -> Result<(), stilra_wlclient::Error> {
//! let (mut source, globals) = Source::<App>::connect()?;
//! let queue = source.handle();
//! let mut app = App::default();
//!
//! app.seat.attach(globals.bind::<WlSeat, App>(&queue, 5)?);
//! source.blocking_dispatch(&mut app)?;
//! # Ok(())
//! # }
//! ```

mod event;
mod keyboard;
mod pinch;
mod pointer;

use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1, wp_cursor_shape_manager_v1,
};

use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    protocol::{
        wl_keyboard::WlKeyboard,
        wl_pointer::WlPointer,
        wl_seat::{self, WlSeat},
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1,
    zwp_pointer_gestures_v1::ZwpPointerGesturesV1,
};

pub use event::{
    BUTTON_LEFT, BUTTON_MIDDLE, BUTTON_RIGHT, KeyEvent, KeyMods, PinchPhase, PointerEvent,
    ScrollSource,
};

use keyboard::Keys;

/// What the app does with input events; the app state implements it.
///
/// `Key` names the app's own windows. [`focus_key`](Self::focus_key) maps a
/// surface to one, and every event carries the key of the focused window.
///
/// ```
/// use stilra_wlclient::wayland_client::protocol::wl_surface::WlSurface;
/// use stilra_wlclient::{PointerEvent, Seat, SeatHandler};
///
/// struct App {
///     seat: Seat<u32>,
///     hovering: bool,
/// }
///
/// impl SeatHandler for App {
///     type Key = u32;
///
///     fn seat(&mut self) -> &mut Seat<u32> {
///         &mut self.seat
///     }
///
///     fn focus_key(&self, _: &WlSurface) -> Option<u32> {
///         Some(1)
///     }
///
///     fn pointer_event(&mut self, _: u32, event: PointerEvent) {
///         self.hovering = !matches!(event, PointerEvent::Leave);
///     }
/// }
/// ```
pub trait SeatHandler: Sized + 'static {
    type Key: Copy + PartialEq + 'static;

    /// The app's seat state.
    fn seat(&mut self) -> &mut Seat<Self::Key>;

    /// The window a surface belongs to; `None` for surfaces the app ignores.
    fn focus_key(&self, surface: &WlSurface) -> Option<Self::Key>;

    /// The pointer did something over window `key`.
    fn pointer_event(&mut self, key: Self::Key, event: PointerEvent) {
        let _ = (key, event);
    }

    /// A key was pressed (or repeated) while window `key` had keyboard focus.
    fn key_event(&mut self, key: Self::Key, event: KeyEvent) {
        let _ = (key, event);
    }

    /// The modifier state changed while window `key` had keyboard focus
    /// (also sent on focus enter, which carries the current state).
    fn modifiers_changed(&mut self, key: Self::Key, mods: KeyMods) {
        let _ = (key, mods);
    }

    /// Keyboard focus left window `key`, or the keyboard went away.
    /// Called while [`Seat::keyboard_focus`] is still set.
    fn keyboard_leave(&mut self, key: Self::Key) {
        let _ = key;
    }
}

/// Which devices a [`Seat`] opens.
///
/// ```text
/// use stilra_wlclient::Seat;
///
/// let seat: Seat<u32> = Seat::<u32>::builder().pointer().keyboard().repeat().build();
///
/// assert!(!seat.is_attached());
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct SeatBuilder {
    pointer: bool,
    keyboard: KeyboardMode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum KeyboardMode {
    #[default]
    Disabled,
    Raw,
    Translated,
    Repeat,
}

impl SeatBuilder {
    /// Build and attach the seat with the requested input capabilities.
    pub fn bind<K, D>(
        self,
        globals: &crate::Globals,
        queue: &QueueHandle<D>,
    ) -> Result<Seat<K>, crate::Error>
    where
        D: Dispatch<WlSeat, ()> + 'static,
    {
        self.bind_with_versions(globals, queue, 1..=8)
    }

    /// Build and attach a seat within the app's supported protocol versions.
    pub fn bind_with_versions<K, D>(
        self,
        globals: &crate::Globals,
        queue: &QueueHandle<D>,
        versions: std::ops::RangeInclusive<u32>,
    ) -> Result<Seat<K>, crate::Error>
    where
        D: Dispatch<WlSeat, ()> + 'static,
    {
        let mut seat = self.build();
        seat.attach(globals.bind_range(queue, versions)?);
        Ok(seat)
    }

    /// Open the pointer when the seat has one.
    pub fn pointer(mut self) -> Self {
        self.pointer = true;
        self
    }

    /// Open the keyboard when the seat has one.
    pub fn keyboard(mut self) -> Self {
        if self.keyboard == KeyboardMode::Disabled {
            self.keyboard = KeyboardMode::Translated;
        }

        self
    }

    /// Deliver physical key presses without reading a keymap.
    ///
    /// Events carry evdev codes with empty text, zero keysyms and no modifiers.
    /// Raw input disables client-side repeat.
    pub fn raw_keyboard(mut self) -> Self {
        self.keyboard = KeyboardMode::Raw;

        self
    }

    /// Repeat held keys per the compositor's rate; implies [`keyboard`](Self::keyboard).
    /// Uses keymap translation.
    pub fn repeat(mut self) -> Self {
        self.keyboard = KeyboardMode::Repeat;

        self
    }

    pub fn build<K>(self) -> Seat<K> {
        Seat {
            wants: self,
            seat: None,
            pointer: None,
            cursor: None,
            cursor_shape: None,
            pointer_enter: 0,
            keyboard: None,
            gestures: None,
            pinch: None,
            pinch_scale: 1.0,
            pointer_focus: None,
            keyboard_focus: None,
            position: (0.0, 0.0),
            serial: 0,
            press_serial: 0,
            button_time: 0,
            axis: pointer::AxisFrame::default(),
            keys: Keys::default(),
        }
    }
}

/// The app's seat: devices, keymap, focus and repeat state.
///
/// `K` is the app's window key, see [`SeatHandler`]. `Seat::default()` opens
/// the pointer and the keyboard without repeat.
///
/// ```text
/// use stilra_wlclient::Seat;
///
/// let seat = Seat::<u32>::default();
///
/// assert_eq!(seat.pointer_focus(), None);
/// assert_eq!(seat.next_repeat(), None);
/// ```
pub struct Seat<K> {
    wants: SeatBuilder,
    seat: Option<WlSeat>,
    pointer: Option<WlPointer>,
    cursor: Option<wp_cursor_shape_device_v1::WpCursorShapeDeviceV1>,
    cursor_shape: Option<wp_cursor_shape_device_v1::Shape>,
    pointer_enter: u32,
    keyboard: Option<WlKeyboard>,
    gestures: Option<ZwpPointerGesturesV1>,
    pinch: Option<ZwpPointerGesturePinchV1>,
    pinch_scale: f64,
    pointer_focus: Option<K>,
    keyboard_focus: Option<K>,
    position: (f64, f64),
    serial: u32,
    press_serial: u32,
    button_time: u32,
    axis: pointer::AxisFrame,
    keys: Keys,
}

impl<K> Default for Seat<K> {
    fn default() -> Self {
        Self::builder().pointer().keyboard().build()
    }
}

impl<K> Seat<K> {
    /// Set a named cursor on the surface that owns pointer focus.
    pub fn set_pointer_cursor<D>(
        &mut self,
        shapes: Option<&wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
        queue: &QueueHandle<D>,
        shape: wp_cursor_shape_device_v1::Shape,
    ) where
        D: Dispatch<wp_cursor_shape_device_v1::WpCursorShapeDeviceV1, ()> + 'static,
    {
        if let (Some(shapes), Some(pointer), Some(_)) = (shapes, &self.pointer, &self.pointer_focus)
            && self.cursor_shape != Some(shape)
        {
            self.cursor
                .get_or_insert_with(|| shapes.get_pointer(pointer, queue, ()))
                .set_shape(self.pointer_enter, shape);
            self.cursor_shape = Some(shape);
        }
    }

    /// Declare the wanted devices; nothing opens until [`attach`](Self::attach).
    pub fn builder() -> SeatBuilder {
        SeatBuilder::default()
    }

    /// Start using a bound `wl_seat` (bind at version 8 or lower).
    pub fn attach(&mut self, seat: WlSeat) {
        self.seat = Some(seat);
    }

    /// Deliver touchpad pinches as [`PointerEvent::Pinch`] when the compositor offers
    /// `zwp_pointer_gestures_v1`; otherwise none arrive. Call right after
    /// [`attach`](Self::attach), before the pointer appears.
    pub fn bind_pinch<D>(&mut self, globals: &crate::Globals, queue: &QueueHandle<D>)
    where
        D: Dispatch<ZwpPointerGesturesV1, ()> + 'static,
    {
        self.gestures = globals.try_bind(queue, 1);
    }

    pub fn is_attached(&self) -> bool {
        self.seat.is_some()
    }

    /// Serial of the last button or key event.
    pub fn serial(&self) -> u32 {
        self.serial
    }

    /// Serial of the last press, for requests such as `xdg_popup.grab`.
    pub fn press_serial(&self) -> u32 {
        self.press_serial
    }

    /// Compositor timestamp in milliseconds of the last pointer button event.
    /// The origin is arbitrary, so compare only with other button times using
    /// `wrapping_sub`.
    pub fn button_time(&self) -> u32 {
        self.button_time
    }

    /// Last pointer position in the focused window's logical pixels.
    pub fn position(&self) -> (f64, f64) {
        self.position
    }

    /// The attached `wl_seat`.
    pub fn wl_seat(&self) -> Option<&WlSeat> {
        self.seat.as_ref()
    }

    /// Window under the pointer.
    pub fn pointer_focus(&self) -> Option<K>
    where
        K: Copy,
    {
        self.pointer_focus
    }

    /// Window that receives keys.
    pub fn keyboard_focus(&self) -> Option<K>
    where
        K: Copy,
    {
        self.keyboard_focus
    }

    /// Monotonic nanosecond time of the next key repeat, for the app's
    /// [`Deadline`](crate::Deadline). `None` while no key repeats.
    pub fn next_repeat(&self) -> Option<u64> {
        self.keys.next_repeat()
    }
}

/// Deliver every key repeat due at `now` (monotonic nanoseconds).
///
/// Call it when the deadline armed from [`Seat::next_repeat`] fires, then arm
/// the deadline again.
///
/// ```no_run
/// # use stilra_wlclient::{Seat, SeatHandler, monotonic_ns};
/// # fn repeat<A: SeatHandler>(app: &mut A) {
/// stilra_wlclient::seat::dispatch_repeats(app, monotonic_ns());
/// # }
/// ```
pub fn dispatch_repeats<H: SeatHandler>(app: &mut H, now: u64) {
    let Some(focus) = app.seat().keyboard_focus else {
        app.seat().keys.release_all();
        return;
    };

    while let Some(event) = app.seat().keys.take_repeat(now) {
        app.key_event(focus, event);
    }
}

/// The compositor removed the seat: release devices and end focus.
///
/// Handlers get the final [`PointerEvent::Leave`] and
/// [`SeatHandler::keyboard_leave`] first.
///
/// ```no_run
/// # use stilra_wlclient::SeatHandler;
/// # fn gone<A: SeatHandler>(app: &mut A) {
/// stilra_wlclient::seat::remove(app);
/// # }
/// ```
pub fn remove<H: SeatHandler>(app: &mut H) {
    drop_pointer(app);
    drop_keyboard(app);

    if let Some(seat) = app.seat().seat.take()
        && seat.version() >= 5
    {
        seat.release();
    }
}

fn drop_pointer<H: SeatHandler>(app: &mut H) {
    if let Some(key) = app.seat().pointer_focus {
        app.pointer_event(key, PointerEvent::Leave);
    }

    let seat = app.seat();

    seat.pointer_focus = None;
    seat.cursor_shape = None;

    if let Some(cursor) = seat.cursor.take() {
        cursor.destroy();
    }

    if let Some(pinch) = seat.pinch.take() {
        pinch.destroy();
    }

    if let Some(pointer) = seat.pointer.take()
        && pointer.version() >= 3
    {
        pointer.release();
    }
}

fn drop_keyboard<H: SeatHandler>(app: &mut H) {
    if let Some(key) = app.seat().keyboard_focus {
        app.keyboard_leave(key);
    }

    let seat = app.seat();

    seat.keyboard_focus = None;
    seat.keys.release_all();

    if let Some(keyboard) = seat.keyboard.take()
        && keyboard.version() >= 3
    {
        keyboard.release();
    }
}

impl<D> Dispatch<WlSeat, (), D> for Seat<D::Key>
where
    D: SeatHandler
        + Dispatch<WlSeat, ()>
        + Dispatch<WlPointer, ()>
        + Dispatch<WlKeyboard, ()>
        + Dispatch<ZwpPointerGesturePinchV1, ()>,
{
    fn event(
        app: &mut D,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<D>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };

        let wants = app.seat().wants;

        if wants.pointer {
            let has = capabilities.contains(wl_seat::Capability::Pointer);

            if has && app.seat().pointer.is_none() {
                let pointer = seat.get_pointer(queue, ());
                let gestures = &app.seat().gestures;
                let pinch = gestures
                    .as_ref()
                    .map(|gestures| gestures.get_pinch_gesture(&pointer, queue, ()));
                app.seat().pinch = pinch;
                app.seat().pointer = Some(pointer);
            } else if !has {
                drop_pointer(app);
            }
        }

        if wants.keyboard != KeyboardMode::Disabled {
            let has = capabilities.contains(wl_seat::Capability::Keyboard);

            if has && app.seat().keyboard.is_none() {
                app.seat().keyboard = Some(seat.get_keyboard(queue, ()));
            } else if !has {
                drop_keyboard(app);
            }
        }
    }
}
