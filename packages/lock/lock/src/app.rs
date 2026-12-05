//! The lock client: Wayland state, input handling and the event loop.

use crate::{
    auth::{Auth, Verdict},
    identity::Identity,
    paint::{Painting, View},
    screen::Screen,
    shake,
};

use std::{
    collections::BTreeMap,
    error::Error,
    io::Read,
    os::{fd::AsFd, unix::net::UnixStream},
    sync::mpsc::{self, Receiver, Sender},
};

use stilra_time::LocalTime;
use stilra_ui::widgets::Secret;
use stilra_wlclient::{
    Deadline, KeyEvent, KeyMods, LockHandler, OutputHandler, OutputId, Outputs, Poll, Seat,
    SeatHandler, SessionLock, Size, Source,
    lock::ExtSessionLockManagerV1,
    monotonic_ns,
    wayland_client::{
        QueueHandle,
        protocol::{
            wl_compositor::WlCompositor, wl_seat::WlSeat, wl_shm::WlShm, wl_surface::WlSurface,
        },
    },
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TOKEN_WAYLAND: u64 = 1;
const TOKEN_TIMER: u64 = 2;
const TOKEN_AUTH: u64 = 3;

/// Evdev codes of the editing keys.
const KEY_ESCAPE: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;

/// Where the client is between asking for the lock and unlocking.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Waiting for the compositor to confirm the lock.
    Locking,
    /// Locked and taking input.
    Ready,
    /// A password check is running; input waits.
    Checking,
}

pub struct App {
    compositor: WlCompositor,
    shm: WlShm,
    lock: Option<SessionLock>,
    stage: Stage,
    outputs: Outputs,
    seat: Seat<OutputId>,
    screens: BTreeMap<OutputId, Screen>,
    secret: Secret,
    auth: Auth,
    verdicts: Receiver<Verdict>,
    verdict_sender: Sender<Verdict>,
    wake: UnixStream,
    identity: Identity,
    painting: Painting,
    caps: bool,
    note: Option<String>,
    shake_started: Option<u64>,
    /// The lock ended (unlocked or refused); the loop leaves with this status.
    exit: Option<i32>,
    /// `drawn` was printed.
    announced: bool,
    queue: QueueHandle<App>,
}

stilra_wlclient::delegate_core!(App);
stilra_wlclient::delegate_outputs!(App);
stilra_wlclient::delegate_seat!(App);
stilra_wlclient::delegate_session_lock!(App);

impl App {
    fn type_key(&mut self, event: KeyEvent) {
        if self.stage != Stage::Ready {
            return;
        }

        match event.key {
            KEY_ENTER => return self.submit(),
            KEY_ESCAPE => self.secret.clear(),
            KEY_BACKSPACE => self.secret.pop(),
            _ => match event.text {
                Some(letter) if !letter.is_control() && !event.mods.ctrl() => {
                    self.secret.push(letter)
                }
                _ => return,
            },
        }

        self.note = None;
        self.shake_started = None;
        self.redraw();
    }

    fn submit(&mut self) {
        if self.secret.is_empty() {
            return;
        }

        let Ok(wake) = self.wake.try_clone() else {
            return;
        };

        self.stage = Stage::Checking;
        self.note = Some("Checking…".into());
        self.auth
            .check(self.secret.reveal(), self.verdict_sender.clone(), wake);
        self.redraw();
    }

    fn verdict(&mut self, verdict: Verdict) {
        self.stage = Stage::Ready;
        self.secret.clear();

        match verdict {
            Verdict::Granted => {
                if let Some(lock) = self.lock.take() {
                    lock.unlock();
                }

                self.exit = Some(0);
                return;
            }
            Verdict::Denied => {
                println!("denied");
                self.note = Some("Wrong password".into());
                self.shake_started = Some(monotonic_ns());
            }
            Verdict::Unavailable(why) => self.note = Some(format!("Cannot check password: {why}")),
        }

        self.redraw();
    }

    fn redraw(&mut self) {
        for screen in self.screens.values_mut() {
            screen.dirty = true;
        }
    }

    /// Horizontal offset of the shake at `now`; ends the animation when it is over.
    fn shake(&mut self, now: u64) -> i32 {
        let Some(started) = self.shake_started else {
            return 0;
        };

        let offset = shake::offset(started, now);

        if offset.is_none() {
            self.shake_started = None;
        }

        offset.unwrap_or(0)
    }

    /// Draws every dirty screen and returns when the loop must wake next.
    fn update(&mut self, now: u64) -> Result<Option<u64>> {
        let time = LocalTime::now();
        let shake = self.shake(now);
        let animating = self.shake_started.is_some();

        if animating || shake != 0 {
            self.redraw();
        }

        let view = View {
            identity: &self.identity,
            time: &time,
            dots: self.secret.len(),
            caps: self.caps,
            note: self.note.as_deref(),
            failed: self.shake_started.is_some() || self.note.as_deref() == Some("Wrong password"),
            shake,
        };

        for screen in self.screens.values_mut() {
            screen.draw(&self.shm, &self.queue, &mut self.painting, &view)?;
        }

        if animating {
            return Ok(Some(now + shake::FRAME_NS));
        }

        let seconds_left = 60 - u64::from(time.second);

        Ok(Some(now + seconds_left * 1_000_000_000))
    }
}

impl LockHandler for App {
    type Key = OutputId;

    fn lock_locked(&mut self) {
        self.stage = Stage::Ready;

        // `lock --watch` waits for this line before it lets the machine suspend.
        println!("locked");
        self.redraw();
    }

    fn lock_finished(&mut self) {
        if self.stage == Stage::Locking {
            eprintln!("lock: another client holds the session lock");
        }

        self.exit = Some(1);
    }

    fn lock_configure(&mut self, id: OutputId, size: Size) {
        if let Some(screen) = self.screens.get_mut(&id) {
            screen.resize(size);
        }
    }
}

impl OutputHandler for App {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    fn output_changed(&mut self, id: OutputId) {
        let Some(lock) = &self.lock else {
            return;
        };

        if self.screens.contains_key(&id) {
            return;
        }

        let Some(output) = self.outputs.get(id) else {
            return;
        };

        let surface = lock.surface(&self.compositor, output.wl_output(), &self.queue, id);

        self.screens.insert(id, Screen::new(surface));
    }

    fn output_removed(&mut self, id: OutputId) {
        self.screens.remove(&id);
    }
}

impl SeatHandler for App {
    type Key = OutputId;

    fn seat(&mut self) -> &mut Seat<OutputId> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<OutputId> {
        self.screens
            .iter()
            .find(|(_, screen)| screen.surface() == surface)
            .map(|(id, _)| *id)
    }

    fn key_event(&mut self, _: OutputId, event: KeyEvent) {
        self.type_key(event);
    }

    fn modifiers_changed(&mut self, _: OutputId, mods: KeyMods) {
        if self.caps != mods.caps() {
            self.caps = mods.caps();
            self.redraw();
        }
    }
}

/// Locks the session and runs until the user unlocks it or the lock is refused.
pub fn run() -> Result<i32> {
    let (mut source, globals) = Source::<App>::connect()?;
    let queue = source.handle();
    let manager: ExtSessionLockManagerV1 = globals.bind(&queue, 1)?;
    let auth = Auth::from_env();
    let (verdict_sender, verdicts) = mpsc::channel();
    let (mut wake_reader, wake) = UnixStream::pair()?;
    let mut seat = Seat::<OutputId>::builder().keyboard().build();

    seat.attach(globals.bind::<WlSeat, App>(&queue, 5)?);

    let identity = Identity::load(auth.user());
    let mut app = App {
        compositor: globals.bind(&queue, 4)?,
        shm: globals.bind(&queue, 1)?,
        lock: Some(SessionLock::request(&manager, &queue)),
        stage: Stage::Locking,
        outputs: Outputs::new(&globals, &queue),
        seat,
        screens: BTreeMap::new(),
        secret: Secret::default(),
        auth,
        verdicts,
        verdict_sender,
        wake,
        identity,
        painting: Painting::new(),
        caps: false,
        note: None,
        shake_started: None,
        exit: None,
        announced: false,
        queue: queue.clone(),
    };

    let ids: Vec<OutputId> = app.outputs.iter().map(|output| output.id()).collect();

    for id in ids {
        app.output_changed(id);
    }

    let mut deadline = Deadline::new()?;
    let poll = Poll::new()?;
    source.watch(&poll, TOKEN_WAYLAND)?;
    deadline.watch(&poll, TOKEN_TIMER)?;
    poll.watch(wake_reader.as_fd(), TOKEN_AUTH)?;

    loop {
        source.dispatch(&mut app)?;

        if let Some(status) = app.exit {
            source.roundtrip(&mut app).ok();

            return Ok(status);
        }

        let wake_at = app.update(monotonic_ns())?;
        deadline.set(wake_at)?;

        // `drawn` tells watchers (and flows) the compositor has the first frame.
        if !app.announced && app.screens.values().any(|screen| screen.drawn) {
            source.roundtrip(&mut app)?;
            println!("drawn");
            app.announced = true;
        }

        // A failed flush means the compositor is gone: the session stays locked there.
        let Ok(armed) = source.prepare(&poll) else {
            return Ok(1);
        };

        if !armed {
            continue;
        }

        let token = poll.wait()?;

        match source.ready(token) {
            Ok(true) => continue,
            Ok(false) => (),
            Err(_) => return Ok(1),
        }

        match token {
            TOKEN_TIMER => deadline.fire()?,
            TOKEN_AUTH => {
                wake_reader.read_exact(&mut [0])?;

                while let Ok(verdict) = app.verdicts.try_recv() {
                    app.verdict(verdict);
                }
            }
            _ => {}
        }
    }
}
