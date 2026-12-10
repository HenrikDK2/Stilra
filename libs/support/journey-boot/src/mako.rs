//! Case `notifications-mako`: with `notifications { backend = mako }` the daemon's toasts are
//! drawn by the real third-party `mako` (the only part the tier-1 notification cases cannot
//! prove): mako connects, a `Notify` call shows its layer surface, a click on it invokes the
//! default action and closes the notification (reason 2), and a timeout closes it (reason 1)
//! and removes the toast.

use crate::control::{Control, Frame};
use crate::host::Host;
use crate::proflogs::{Case, with_desktop};
use crate::session::{Desktop, Options};
use std::io;
use std::panic;
use std::time::{Duration, Instant};
use stilra_dbus::testing::ScriptedPeer;
use stilra_dbus::{Kind, Message, Type, Value};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const BTN_LEFT: u32 = 0x110;
const STEP: Duration = Duration::from_secs(10);

pub const CASE: Case = Case {
    name: "notifications-mako",
    doc: "docs/behavior/behavior-surfaces.md#notifications",
    risk: "the mako backend shows no toast, a click does not invoke the default action, or an \
           expiry leaves the toast up",
    run,
};

/// The scripted bus peer: `Notify` and the daemon's signals.
struct Notifier(ScriptedPeer);

impl Notifier {
    fn notify(&mut self, summary: &str, timeout: i32, actions: &[&str]) -> u32 {
        let actions = actions.iter().map(|text| Value::String((*text).into()));
        let body = vec![
            Value::String("Journey".into()),
            Value::U32(0),
            Value::String(String::new()),
            Value::String(summary.into()),
            Value::String("mako toast".into()),
            Value::Array(Type::Basic('s'), actions.collect()),
            Value::dict_sv(Vec::new()),
            Value::I32(timeout),
        ];
        let serial = self
            .0
            .bus
            .send(Message::call(NAME, PATH, NAME, "Notify", body))
            .expect("send Notify");
        let reply = self.0.reply(serial);
        let [Value::U32(id)] = reply.body[..] else {
            panic!("Notify answered {:?}", reply.body)
        };

        id
    }

    /// Block until signal `member` arrives; its body.
    fn signal(&mut self, member: &str) -> io::Result<Vec<Value>> {
        // `receive` panics when nothing arrives within its 5 s readiness wait.
        let peer = &mut self.0;
        panic::catch_unwind(panic::AssertUnwindSafe(|| {
            peer.receive(|m| m.kind == Kind::Signal && m.member.as_deref() == Some(member))
                .body
        }))
        .map_err(|_| io::Error::other(format!("no {member} signal within 5 s")))
    }
}

/// Bounding box of the pixels of the top-right quadrant that differ between two frames.
fn changed(before: &Frame, after: &Frame) -> Option<[usize; 4]> {
    let (width, height) = (after.width as usize, after.height as usize);
    let stride = after.stride as usize;
    let mut found: Option<[usize; 4]> = None;

    for y in 0..height / 4 {
        for x in width / 2..width {
            let at = y * stride + x * 4;

            if before.pixels.get(at..at + 3) != after.pixels.get(at..at + 3) {
                let [x0, y0, x1, y1] = found.unwrap_or([x, y, x, y]);
                found = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
            }
        }
    }

    found
}

/// Re-read frames (no frame event exists; 10 ms tick) until `ready` accepts one.
fn until_frame(
    control: &mut Control,
    what: &str,
    mut ready: impl FnMut(&Frame) -> bool,
) -> io::Result<Frame> {
    let deadline = Instant::now() + STEP;

    loop {
        let frame = control.frame()?;

        if ready(&frame) {
            return Ok(frame);
        }

        if Instant::now() > deadline {
            return Err(io::Error::other(format!("timed out waiting for {what}")));
        }

        std::thread::sleep(Duration::from_millis(10));
    }
}

fn steps(desktop: &mut Desktop) -> io::Result<()> {
    let address = format!("unix:path={}", desktop.dir.runtime.join("bus").display());
    let mut notifier = Notifier(ScriptedPeer::connect(&address));
    notifier
        .0
        .bus
        .add_match(&format!("type='signal',interface='{NAME}'"))
        .map_err(io::Error::other)?;
    let control = desktop.control();
    // The desktop is at rest when two frames in a row match (wallpaper and panel settled).
    let mut last = Vec::new();
    let idle = until_frame(control, "a settled desktop", |f| {
        let same = !f.pixels.is_empty() && f.pixels == last;
        last.clone_from(&f.pixels);
        same
    })?;

    // A sticky toast with the default action; mako maps its layer surface.
    let id = notifier.notify("Standalone toast", 0, &["default", "Open"]);
    let shown = until_frame(control, "the mako toast", |f| changed(&idle, f).is_some())?;
    let [x0, y0, x1, y1] = changed(&idle, &shown).expect("checked above");
    let log = desktop.log_tail("wm.log", 1 << 20);

    if !log.contains("/mako\" msg=client connected") {
        return Err(io::Error::other("the toast was not drawn by mako"));
    }

    let control = desktop.control();
    control.pointer_motion(((x0 + x1) / 2) as f64, ((y0 + y1) / 2) as f64)?;
    control.pointer_button(BTN_LEFT, true)?;
    control.pointer_button(BTN_LEFT, false)?;

    match notifier.signal("ActionInvoked")?[..] {
        [Value::U32(got), Value::String(ref key)] if got == id && key == "default" => {}
        ref other => return Err(io::Error::other(format!("ActionInvoked {other:?}"))),
    }

    match notifier.signal("NotificationClosed")?[..] {
        [Value::U32(got), Value::U32(2)] if got == id => {}
        ref other => return Err(io::Error::other(format!("click closed with {other:?}"))),
    }

    until_frame(control, "the clicked toast to leave", |f| {
        changed(&idle, f).is_none()
    })?;

    // A one-second timeout elapses on the session's virtual clock: reason 1, toast gone.
    let id = notifier.notify("Ordinary message", 1000, &[]);
    until_frame(control, "the timed toast", |f| changed(&idle, f).is_some())?;
    control.advance_clock(1_000_000_000)?;

    match notifier.signal("NotificationClosed")?[..] {
        [Value::U32(got), Value::U32(1)] if got == id => {}
        ref other => return Err(io::Error::other(format!("expiry closed with {other:?}"))),
    }

    until_frame(control, "the expired toast to leave", |f| {
        changed(&idle, f).is_none()
    })?;

    Ok(())
}

fn run(host: &Host, index: usize) -> io::Result<()> {
    let options = Options {
        name: format!("notifications-mako-{index}"),
        config: "notifications {\n backend = mako\n}\n".into(),
        desktop_entries: Vec::new(),
        env: Vec::new(),
    };

    with_desktop(host, &options, |_| Ok(()), |desktop, ()| steps(desktop))
}
