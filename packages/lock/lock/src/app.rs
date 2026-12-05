//! The lock client: Wayland state, input handling and the event loop.

mod seat;

use crate::{
    auth::{Auth, Verdict},
    fingerprint::{Fingerprint, Status},
    identity::Identity,
    paint::{Painting, View},
    screen::Screen,
    shake,
};

use std::{
    error::Error,
    io::Read,
    os::{fd::AsFd, unix::net::UnixStream},
    sync::mpsc::{self, Receiver, Sender},
};

use stilra_app::{LockViews, lock_views};
use stilra_time::LocalTime;
use stilra_ui::widgets::Secret;
use stilra_wlclient::{
    ClientWait, KeyEvent, OutputId, Poll, Seat, Source, Wake, monotonic_ns,
    wayland_client::protocol::wl_seat::WlSeat,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TOKEN_AUTH: u64 = 3;
const TOKEN_FINGERPRINT: u64 = 4;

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
    stage: Stage,
    seat: Seat<OutputId>,
    screens: LockViews<Self, Screen>,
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
}

lock_views!(App, screens, granted, finished);
stilra_wlclient::delegate_seat!(App);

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
                self.screens.unlock();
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
        self.screens.invalidate();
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
    fn update(&mut self, now: u64) -> Result<(u64, bool)> {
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

        let painted = self.screens.paint(|_, screen, size, memory| {
            screen.draw(size, memory, &mut self.painting, &view);
        })?;

        let interval = if animating {
            shake::FRAME_NS
        } else {
            (60 - u64::from(time.second)) * 1_000_000_000
        };

        Ok((now + interval, painted > 0))
    }

    fn granted(&mut self) {
        self.stage = Stage::Ready;

        // `lock --watch` waits for this line before it lets the machine suspend.
        println!("locked");
        self.redraw();
    }

    fn finished(&mut self) {
        if self.stage == Stage::Locking {
            eprintln!("lock: another client holds the session lock");
        }

        self.exit = Some(1);
    }
}

/// Locks the session and runs until the user unlocks it or the lock is refused.
pub fn run() -> Result<i32> {
    let (source, globals) = Source::<App>::connect()?;
    let queue = source.handle();
    let auth = Auth::from_env();
    let (verdict_sender, verdicts) = mpsc::channel();
    let (mut wake_reader, wake) = UnixStream::pair()?;
    let mut seat = Seat::<OutputId>::builder().keyboard().build();

    seat.attach(globals.bind::<WlSeat, App>(&queue, 5)?);

    let identity = Identity::load(auth.user());
    let mut app = App {
        stage: Stage::Locking,
        seat,
        screens: LockViews::request(&globals, &queue)?,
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
    };

    let mut wait = ClientWait::new(source, Poll::new()?)?;
    wait.poll().watch(wake_reader.as_fd(), TOKEN_AUTH)?;
    let mut fingerprint = None;
    let mut announced = false;

    loop {
        wait.dispatch_pending(&mut app)?;

        if let Some(status) = app.exit {
            wait.roundtrip(&mut app).ok();

            return Ok(status);
        }

        let (wake_at, painted) = app.update(monotonic_ns())?;
        wait.set_deadline(Some(wake_at))?;

        // `drawn` tells watchers (and flows) the compositor has the first frame.
        if !announced && painted {
            wait.roundtrip(&mut app)?;
            println!("drawn");
            announced = true;
            fingerprint = Fingerprint::open(app.auth.user(), wait.poll(), TOKEN_FINGERPRINT).ok();
        }

        match wait.wait(false)? {
            Wake::Disconnected(_) => return Ok(1),
            Wake::External(TOKEN_FINGERPRINT) => {
                if let Some(reader) = &mut fingerprint {
                    match reader.ready(wait.poll(), TOKEN_FINGERPRINT) {
                        Ok(Status::Matched) => app.verdict(Verdict::Granted),
                        Ok(Status::Pending) => {}
                        Ok(Status::Unavailable) | Err(_) => fingerprint = None,
                    }
                }
            }
            Wake::External(TOKEN_AUTH) => {
                wake_reader.read_exact(&mut [0])?;

                while let Ok(verdict) = app.verdicts.try_recv() {
                    app.verdict(verdict);
                }
            }
            _ => {}
        }
    }
}
