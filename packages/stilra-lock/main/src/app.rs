//! The lock client: Wayland state, input handling and the event loop.

mod handoff;
mod note;
mod paint;
use note::Note;
mod seat;

use crate::{
    auth::{Auth, Verdict},
    background::explicit,
    late::Late,
};

use std::ops::ControlFlow;

use stilra_app::{
    LockViews, Runtime, lock_views,
    text_field::{self, Clipboard, ClipboardClient, Credential, Paste},
};

use stilra_lock_screen::{
    Identity, Painting, Screen, View,
    feel::Feel,
    motion::{FRAME_NS, PACED_FALLBACK_NS},
    sign_in,
};

mod clock;
use stilra_input::keys::{KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER};
use stilra_time::LocalTime;
use stilra_ui::TextEdit;
use stilra_wlclient::{KeyEvent, OutputId, Seat, monotonic_ns};

type Result<T> = std::io::Result<T>;

const PASSWORD_CAPACITY: usize = 16 * 1024;

fn submit_key(key: u32) -> bool {
    matches!(key, KEY_ENTER | KEY_KEYPAD_ENTER)
}

/// Where the client is between asking for the lock and unlocking.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Waiting for the compositor to confirm the lock.
    Locking,
    /// Locked and taking input.
    Ready,
    /// A password check is running; input waits.
    Checking,
    /// Access is granted; the content leaves before the lock ends.
    Leaving,
}

pub struct App {
    stage: Stage,
    seat: Seat<OutputId>,
    cursor_shapes:
        Option<stilra_wlclient::cursor_shapes::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    queue: stilra_wlclient::wayland_client::QueueHandle<Self>,
    clipboard: Option<Clipboard>,
    screens: LockViews<Self, Screen>,
    sign_in: sign_in::Handoff,
    compositor: Option<u32>,
    /// Absent in tests that choose the picture.
    late: Option<Late>,
    secret: TextEdit<Credential>,
    auth: Auth,
    verdicts: stilra_app::Mailbox<Verdict>,
    identity: Identity,
    painting: Painting,
    clock: clock::Clock,
    displayed_minute: Option<LocalTime>,
    /// Whether the password field showed the keyboard's focus in the last frame.
    field_focused: bool,
    caps: bool,
    note: Option<Note>,
    feel: Feel,
    /// Clock reading of the last motion frame: a wakeup at the same instant (a buffer
    /// release) has nothing new to draw.
    motion_at: u64,
    /// The lock ended (unlocked or refused); the loop leaves with this status.
    exit: Option<i32>,
}

lock_views!(App, screens, granted, finished);
stilra_wlclient::delegate_seat!(App);
stilra_app::delegate_text_clipboard!(App);

impl ClipboardClient for App {
    fn text_clipboard(&mut self) -> Option<&mut Clipboard> {
        self.clipboard.as_mut()
    }

    fn text_paste(&mut self, paste: Paste) {
        if self.stage == Stage::Ready
            && self.seat.keyboard_focus().is_some()
            && paste.apply(&mut self.secret)
        {
            self.redraw();
        }
    }
}

// Compare the visible wall time so a resume or clock adjustment also updates the date.
fn clock_changed(previous: &mut Option<LocalTime>, mut time: LocalTime) -> bool {
    time.second = 0;
    previous.replace(time) != Some(time)
}

impl App {
    fn type_key(&mut self, event: KeyEvent) {
        if self.stage != Stage::Ready {
            return;
        }

        if let Some(clipboard) = &mut self.clipboard
            && clipboard.key(
                &self.queue,
                self.seat.serial(),
                &mut self.secret,
                event,
                false,
            )
        {
            return;
        }

        match event.key {
            key if submit_key(key) => return self.submit(),
            KEY_ESC => self.secret.clear(),
            _ if text_field::key(&mut self.secret, event) => {}
            _ => return,
        }

        self.note = None;
        self.feel.stop_shake();
        self.redraw();
    }

    fn submit(&mut self) {
        self.stage = Stage::Checking;
        self.note = Some(Note::Info("Checking…".into()));
        let password = std::mem::replace(&mut self.secret, Credential::field(PASSWORD_CAPACITY));
        self.auth.check(password, self.verdicts.clone());
        self.redraw();
    }

    fn verdict(&mut self, verdict: Verdict) {
        self.stage = Stage::Ready;
        self.secret.clear();

        match verdict {
            Verdict::Granted => {
                self.note = None;

                if self.feel.leave(monotonic_ns()) {
                    self.stage = Stage::Leaving;
                    self.redraw();
                } else {
                    self.unlock();
                }

                return;
            }
            Verdict::Denied => {
                println!("denied");
                self.note = Some(Note::Failure("Wrong password".into()));
                self.feel.start_shake(monotonic_ns());
            }
            Verdict::Unavailable(why) => {
                self.note = Some(Note::Failure(format!("Cannot check password: {why}")))
            }
        }

        self.redraw();
    }

    fn redraw(&mut self) {
        self.screens.invalidate_content();
    }

    fn unlock(&mut self) {
        self.screens.unlock();
        self.exit = Some(0);
    }

    /// Draws every dirty screen and returns when the loop must wake next.
    fn update(&mut self, now: u64) -> Result<(u64, bool)> {
        let time = self.clock.read();
        if clock_changed(&mut self.displayed_minute, time) {
            self.screens.invalidate_region(sign_in::clock_region);
        }

        if self.stage == Stage::Leaving && self.feel.left(now) {
            self.unlock();
            return Ok((now, false));
        }

        let typed = self.secret.value().chars().count();
        let motion = self.feel.sample(now, typed);

        if (motion.moving || motion.frame.repaint) && now != self.motion_at {
            self.motion_at = now;
            self.redraw();
        }

        // Whichever output's surface has the keyboard: what is typed goes to the field.
        let focused = self.seat.keyboard_focus().is_some() && self.stage == Stage::Ready;

        if self.field_focused != focused {
            self.field_focused = focused;
            self.redraw();
        }

        let (caret_due, damage) = text_field::advance(&mut self.secret, focused, now);

        if let Some(rect) = damage {
            self.screens.invalidate_rect(rect);
        }

        let painted = self.paint(&time, focused, &motion)?;

        // Start the entrance once content is on screen, then draw its first moving frame.
        let started = painted > 0 && self.sign_in.visible() && self.feel.begin(now);

        if started {
            self.redraw();
        }

        let interval = if motion.moving || started {
            if self.screens.presented() {
                FRAME_NS
            } else {
                PACED_FALLBACK_NS
            }
        } else {
            (60 - u64::from(time.second)) * 1_000_000_000
        };

        // `drawn` (and the watcher's suspend) waits for a frame after `locked`,
        // which the compositor sends once the locked scene is presented.
        Ok((
            (now + interval).min(caret_due.unwrap_or(u64::MAX)),
            painted > 0 && self.stage != Stage::Locking,
        ))
    }

    fn granted(&mut self) {
        self.stage = Stage::Ready;

        // Logs the compositor's confirmation; `drawn` follows with the next frame.
        println!("locked");
        self.screens.invalidate();
    }

    fn finished(&mut self) {
        if self.stage == Stage::Locking {
            stilra_log::warn!("app", "lock: another client holds the session lock");
            self.exit = Some(stilra_app::lock_watch::ALREADY_LOCKED);
            return;
        }

        self.exit = Some(1);
    }
}

/// Locks the session and runs until the user unlocks it or the lock is refused.
pub fn run() -> Result<i32> {
    stilra_sys::secret::disable_dumps()?;
    let (mut runtime, globals) = Runtime::<App>::connect()?;
    runtime.on_fonts_ready(App::redraw)?;
    let queue = runtime.queue();
    let auth = Auth::from_env();
    let seat = Seat::<OutputId>::builder()
        .keyboard()
        .pointer()
        .bind(&globals, &queue)?;
    let clipboard = Clipboard::watched(&globals, &seat, &mut runtime)?;

    let preference = stilra_app::motion::MotionPreference::session();
    let identity = Identity::load(auth.user());
    let screens = LockViews::request(&globals, &queue)?.native_scale();
    let late = explicit().is_none().then(Late::new).transpose()?;
    if let Some(late) = &late {
        runtime.on_readable(late.folders(), |app, folders| {
            folders.drain(|_| {})?;
            app.show_arrived();
            Ok(true)
        })?;
    }
    let mut app = App {
        stage: Stage::Locking,
        seat,
        cursor_shapes: globals.try_bind(&queue, 1),
        queue,
        clipboard,
        screens,
        sign_in: sign_in::Handoff::default(),
        compositor: globals.compositor_pid(),
        late,
        secret: Credential::field(PASSWORD_CAPACITY),
        auth,
        verdicts: runtime.model_mailbox(App::verdict)?,
        identity,
        painting: Painting::new(),
        clock: Default::default(),
        displayed_minute: None,
        field_focused: false,
        caps: false,
        note: None,
        feel: Feel::new(|ms| preference.duration_ns(ms)),
        motion_at: 0,
        exit: None,
    };

    runtime.run_lock(
        &mut app,
        |app, now| match app.exit {
            Some(status) => Ok(ControlFlow::Break(status)),
            None => Ok(ControlFlow::Continue(app.update(now)?)),
        },
        |_, _| Ok(()),
    )
}

#[cfg(test)]
mod tests;
