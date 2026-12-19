//! Stilra's greetd client, presented on a private compositor connection.

mod accounts;
mod auth;
mod backdrop_service;
mod choices;
mod input;
mod paint;
mod pointer;
mod remember;
mod transitions;
mod view;

use std::thread;

use stilra_app::{LockViews, Mailbox, Runtime, lock_views};
use stilra_lock_screen::{
    Painting,
    feel::Feel,
    sign_in::{AccountMotion, Control, Screen},
};

use stilra_app::text_field::{Clipboard, ClipboardClient, Credential, Paste};
use stilra_greetd::{Client, Prompt};
use stilra_login::PowerAction;
use stilra_time::LocalTime;
use stilra_ui::TextEdit;
use stilra_wlclient::{OutputId, Seat};

type Result<T> = std::io::Result<T>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Stage {
    Locking,
    Choose,
    Busy,
    Prompt(Prompt),
    /// Greetd accepted the session; the content leaves before the greeter exits.
    Leaving,
    /// Exit animation finished; painting one final sharp frame on every output.
    Finishing(u64),
    /// The final, sharp frame was committed at this time; exit once it is on screen.
    Shown(u64),
    Exit(i32),
}

/// The UI owns each conversation; one request at a time borrows the socket.
struct App {
    screens: LockViews<Self, Screen>,
    seat: Seat<OutputId>,
    pointer: pointer::Feedback,
    queue: stilra_wlclient::wayland_client::QueueHandle<Self>,
    clipboard: Option<Clipboard>,
    stage: Stage,
    focus: Control,
    painting: Painting,
    field_output: Option<OutputId>,
    time: LocalTime,
    clock_deadline_monotonic_ns: u64,
    users: Vec<choices::User>,
    user_labels: Vec<String>,
    other: Option<choices::User>,
    picker: Option<accounts::Picker>,
    motion: AccountMotion,
    feel: Feel,
    remember: remember::Remember,
    sessions: Vec<choices::Session>,
    user: usize,
    session: usize,
    starting_session: Option<usize>,
    /// `Shown` only once the final frame was presented before the exit.
    ending: stilra_login::greeter::Ending,
    session_labels: Vec<String>,
    menu: Option<usize>,
    suspend: bool,
    background: view::Background,
    appearance: Mailbox<(u64, view::Appearance)>,
    secret: TextEdit<Credential>,
    caps: bool,
    note: String,
    failed: bool,
    client: Option<Client>,
    auth: Mailbox<auth::Result>,
    power: Mailbox<std::io::Result<()>>,
}

lock_views!(App, screens, granted, finished);
stilra_wlclient::delegate_seat!(App);
stilra_app::delegate_text_clipboard!(App);

impl ClipboardClient for App {
    fn text_clipboard(&mut self) -> Option<&mut Clipboard> {
        self.clipboard.as_mut()
    }

    fn text_paste(&mut self, paste: Paste) {
        if self.seat.keyboard_focus().is_none() {
            return;
        }

        let changed = if let Some(picker) = &mut self.picker {
            picker.paste(paste, &self.users)
        } else {
            self.answer_focused() && paste.apply(&mut self.secret)
        };

        if changed {
            self.screens.invalidate();
        }
    }
}

impl App {
    fn granted(&mut self) {
        self.choose();
        self.load_wallpaper();
    }

    fn finished(&mut self) {
        self.stage = Stage::Exit(1);
    }

    fn choose(&mut self) {
        self.stage = Stage::Choose;
        self.focus = if self.selected_user().is_some() {
            Control::Answer
        } else {
            Control::User
        };
        self.failed = false;
        self.menu = None;
        self.picker = None;
        self.secret.clear();
        self.note.clear();
        self.screens.invalidate();
    }

    fn request(&mut self, request: auth::Request) {
        let mail = self.auth.clone();
        let client = self.client.take();
        self.secret.clear();
        self.stage = Stage::Busy;
        self.failed = false;
        self.note = "Please wait…".into();
        self.screens.invalidate();

        if let Err(error) = thread::Builder::new().name("greetd".into()).spawn(move || {
            let _ = mail.send(request.run(client));
        }) {
            self.failure(error.to_string());
        }
    }

    fn received(&mut self, result: auth::Result) {
        self.client = result.client;

        match result.outcome {
            auth::Outcome::Ready => {
                let session = &self.sessions[self.session];
                self.starting_session = Some(self.session);
                stilra_log::info!(
                    "session",
                    session = session.id,
                    exec = session.command,
                    "session selected"
                );
                self.request(auth::Request::Start {
                    command: session.command.clone(),
                    desktop: session.desktop.clone(),
                });
            }
            auth::Outcome::Prompt(kind, text) => {
                self.stage = Stage::Prompt(kind);
                self.focus = match kind {
                    Prompt::Secret | Prompt::Visible => Control::Answer,
                    Prompt::Info | Prompt::Error => Control::Submit,
                };
                self.failed = kind == Prompt::Error;
                self.note = if kind == Prompt::Secret && auth::standard_password(&text) {
                    String::new()
                } else {
                    text
                };
            }
            auth::Outcome::Failed(error) => self.failure(error),
            auth::Outcome::Cancelled => self.choose(),
            auth::Outcome::Started => self.leave(),
        }

        self.screens.invalidate();
    }
}

fn greeter_screen_scale(screens: LockViews<App, Screen>) -> LockViews<App, Screen> {
    // Fractional headless captures need the same logical scale as the desktop.
    if stilra_sys::test_var!("WM_TEST_GREETER_SCALE_120").is_some() {
        screens
    } else {
        screens.native_scale()
    }
}

fn run() -> Result<i32> {
    stilra_sys::secret::disable_dumps()?;
    // Rust's stack-overflow handler swallows a sent SIGSEGV; a fault must end the greeter.
    stilra_sys::event::install_fault_handlers(|| {})?;
    run_greeter()
}

/// The remembered user (else the first) and that user's remembered session.
fn remembered(
    users: &[choices::User],
    remember: &remember::Remember,
    sessions: &[choices::Session],
) -> (usize, usize) {
    let user = users
        .iter()
        .position(|user| user.name == remember.last())
        .unwrap_or(0);
    let remembered = users
        .get(user)
        .and_then(|user| remember.session(&user.name));
    let session = remembered
        .and_then(|id| sessions.iter().position(|session| session.id == id))
        .unwrap_or(0);
    stilra_log::info!(
        "session",
        remembered = remembered,
        session = sessions[session].id,
        "session default"
    );
    (user, session)
}

fn run_greeter() -> Result<i32> {
    let handoff = stilra_login::greeter::Notification::inherited();
    let (sessions, session_labels): (Vec<_>, Vec<_>) = choices::sessions().into_iter().unzip();

    if sessions.is_empty() {
        return Err(std::io::Error::other("No Wayland sessions found"));
    }

    let (mut runtime, globals) = Runtime::<App>::connect()?;
    runtime.on_fonts_ready(|app| app.screens.invalidate())?;
    let queue = runtime.queue();
    let seat = Seat::<OutputId>::builder()
        .keyboard()
        .pointer()
        .bind(&globals, &queue)?;
    let clipboard = Clipboard::watched(&globals, &seat, &mut runtime)?;

    let suspend = runtime.model_mailbox(|app, available| {
        app.suspend = available;
        app.screens.invalidate();
    })?;
    thread::spawn(move || {
        if PowerAction::can_suspend().unwrap_or(false) {
            let _ = suspend.send(true);
        }
    });

    let users = choices::users();
    let remember = remember::Remember::load();
    let (user, session) = remembered(&users, &remember, &sessions);
    let user_labels = users
        .iter()
        .map(|user| {
            if user.label == user.name {
                user.label.clone()
            } else {
                format!("{} · {}", user.label, user.name)
            }
        })
        .collect();

    let screens = greeter_screen_scale(LockViews::request(&globals, &queue)?);
    let mut app = App {
        screens,
        seat,
        pointer: pointer::Feedback::new(&globals, &queue),
        queue,
        clipboard,
        stage: Stage::Locking,
        starting_session: None,
        ending: stilra_login::greeter::Ending::TimedOut,
        focus: Control::Answer,
        painting: Painting::for_greeter(),
        field_output: None,
        time: LocalTime::now(),
        clock_deadline_monotonic_ns: 0,
        users,
        user_labels,
        other: None,
        picker: None,
        motion: AccountMotion::new(user),
        feel: Feel::new(|ms| {
            stilra_app::animations::duration(std::time::Duration::from_millis(ms))
        }),
        remember,
        sessions,
        session_labels,
        menu: None,
        suspend: false,
        background: view::Background::default(),
        appearance: runtime.model_mailbox(|app, (revision, assets)| {
            app.appearance_loaded(revision, assets);
        })?,
        user,
        session,
        secret: Credential::field(input::MAX_ANSWER * 4),
        caps: false,
        note: String::new(),
        failed: false,
        client: None,
        auth: runtime.model_mailbox(App::received)?,
        power: runtime.model_mailbox(|app, result: std::io::Result<()>| match result {
            Ok(()) => app.choose(),
            Err(error) => app.failure(format!("Power action failed: {error}")),
        })?,
    };

    let status = runtime.run_lock(&mut app, App::frame, |_, _| Ok(()))?;

    if status == 0 {
        app.accepted_session(handoff);
    }

    Ok(status)
}

fn main() {
    if std::env::args_os().skip(1).eq(["--backdrop-service"]) {
        let _logs = stilra_log::init("greeter-backdrop");
        return stilra_app::command("greeter-backdrop", backdrop_service::run);
    }

    let _logs = stilra_log::init_session("stilra-greeter");

    stilra_app::command_status("stilra-greeter", || {
        stilra_app::profiling::on_exit("stilra-greeter", run)
    });
}
