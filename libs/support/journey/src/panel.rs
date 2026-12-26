//! Helpers the PPD port cases share: Seek's card geometry and result rows, and the
//! desktop-entry stand-ins that record what an app was asked to open.

use crate::{Frame, Input, Journey, Pixels, frame};
use std::path::{Path, PathBuf};
use stilra_wm_control::Compositor;

/// Seek's layer namespace.
pub const SEEK: &str = "stilra-seek";
/// Logical card size (`Overlay::dialog` in stilra-seek).
pub const CARD: (i32, i32) = (560, 272);

/// Output position of card point `(x, y)` (seek.py `position` at scale 1).
pub fn card_point(frame: &Frame, (x, y): (i32, i32)) -> (i32, i32) {
    let (width, height) = (frame.width as i32, frame.height as i32);
    let card = CARD.0.min(width - 32);
    let top = (height / 4).min(height - CARD.1 - 16).max(0);

    (width / 2 + x - card / 2, top + y)
}

/// The colour at card point `(x, y)`.
pub fn card_pixel(frame: &Frame, point: (i32, i32)) -> [u8; 3] {
    let (x, y) = card_point(frame, point);

    frame.rgb(x as usize, y as usize)
}

/// Whether result row `row` is selected (the warm selection backing at its left).
pub fn mark(frame: &Frame, row: i32) -> bool {
    let [r, _, b] = card_pixel(frame, (20, 98 + 54 * row));

    r > 45 && i32::from(r) > i32::from(b) + 15
}

/// Whether the card area `(x, y, w, h)` (card coordinates) is flat `color`.
pub fn card_flat(frame: &Frame, (x, y, w, h): (i32, i32, i32, i32), color: [u8; 3]) -> bool {
    let (left, top) = card_point(frame, (x, y));

    frame.uniform([left, top, w, h], color, 2)
}

/// Writes `body` to `dir/name` (creating `dir`) and returns the path.
pub fn write(dir: &Path, name: &str, body: &str) -> PathBuf {
    std::fs::create_dir_all(dir).expect("create the fixture folder");
    let path = dir.join(name);
    std::fs::write(&path, body).expect("write the fixture file");

    path
}

/// Writes a `width`x`height` PNG of equal-width vertical stripes of `colors`.
pub fn png(path: &Path, width: usize, height: usize, colors: &[[u8; 3]]) {
    let stripe = width / colors.len();
    let pixels = (0..width * height)
        .map(|at| {
            let [r, g, b] = colors[(at % width / stripe).min(colors.len() - 1)];
            0xFF00_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
        })
        .collect();
    let bytes = stilra_image_encode::Png::encode(&stilra_image_api::Image {
        width,
        height,
        pixels,
    })
    .expect("encode the fixture PNG");
    std::fs::write(path, bytes).expect("write the fixture PNG");
}

/// Moves the pointer to `(x, y)` and presses and releases `button` (evdev code).
pub fn click<C: Compositor>(journey: &mut Journey<C>, (x, y): (i32, i32), button: u32) {
    journey.input(Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    });
    // The app sees the pointer enter before the press, as with a real hand.
    journey.frames(2);
    journey.input(Input::Button {
        code: button,
        down: true,
    });
    journey.input(Input::Button {
        code: button,
        down: false,
    });
}

/// Config text letting the real panel act as the launched panel. Test apps connect
/// over a socket pair the compositor's process makes, so it sees
/// [`compositor_exe`](crate::compositor_exe) as their executable: the rule names it.
pub fn panel_control() -> String {
    let exe = crate::compositor_exe();
    let name = exe.to_string_lossy();

    format!("\napp {name} {{\n panel-control = allow\n}}\n")
}

/// The case environment's directory `variable` (`XDG_DATA_HOME`, `XDG_CONFIG_HOME`, ...).
pub fn xdg(variable: &str) -> PathBuf {
    std::env::var_os(variable)
        .unwrap_or_else(|| panic!("{variable} is not set in the case environment"))
        .into()
}

/// The Pulse native socket path of this case (`$XDG_RUNTIME_DIR/pulse/native`), its
/// directory made: clients find it with no environment.
pub fn pulse_socket() -> PathBuf {
    let dir = xdg("XDG_RUNTIME_DIR").join("pulse");
    std::fs::create_dir_all(&dir).expect("create the pulse directory");

    dir.join("native")
}

/// Events of a fake that blocks for its next one (`Pulse::next_event`), forwarded from a
/// thread so a case waits for them with [`Journey::until`] and the virtual clock keeps
/// running, instead of blocking the thread that serves the compositor.
pub struct Events<T> {
    receiver: std::sync::mpsc::Receiver<T>,
    held: Vec<T>,
}

impl<T: Send + 'static> Events<T> {
    pub fn forward(mut next: impl FnMut() -> T + Send + 'static) -> Self {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || while sender.send(next()).is_ok() {});

        Self {
            receiver,
            held: Vec::new(),
        }
    }

    /// Serves until an event accepted by `matches` arrived; earlier others are kept.
    pub fn until<C: Compositor>(
        &mut self,
        journey: &mut Journey<C>,
        what: &str,
        matches: impl Fn(&T) -> bool,
    ) -> T {
        let mut found = None;
        journey.until(what, |_| {
            self.held.extend(self.receiver.try_iter());
            found = self
                .held
                .iter()
                .position(&matches)
                .map(|index| self.held.remove(index));

            found.is_some()
        });

        found.expect("the matching event")
    }

    /// Events that arrived and were not taken.
    pub fn pending(&mut self) -> &[T] {
        self.held.extend(self.receiver.try_iter());

        &self.held
    }
}

/// Installs a desktop entry `name` whose handler records its first argument in
/// `opened` (atomically, so a reader never sees half a path), and makes it the
/// default for `mime`. Returns the `opened` path.
pub fn recording_handler<C: Compositor>(journey: &Journey<C>, name: &str, mime: &str) -> PathBuf {
    let dir = journey.home().join("handlers");
    let handler = write(
        &dir,
        &format!("{name}.sh"),
        "printf '%s' \"$1\" > \"$2.tmp\"; mv \"$2.tmp\" \"$2\"\n",
    );
    let opened = dir.join(format!("{name}.opened"));
    write(
        &xdg("XDG_DATA_HOME").join("applications"),
        &format!("{name}.desktop"),
        &format!(
            "[Desktop Entry]\nType=Application\nName=Journey {name}\nNoDisplay=true\n\
             Exec=sh \"{}\" %f \"{}\"\nMimeType={mime};\n",
            handler.display(),
            opened.display()
        ),
    );
    write(
        &xdg("XDG_CONFIG_HOME"),
        "mimeapps.list",
        &format!("[Default Applications]\n{mime}={name}.desktop;\n"),
    );

    opened
}

/// Launches Seek (`exe` is `env!("CARGO_BIN_EXE_stilra-seek")`), waits until its card
/// is drawn, and returns the app index.
pub fn open_seek<C: Compositor>(journey: &mut Journey<C>, exe: &str) -> usize {
    let before = journey.frame();
    let seek = journey.launch(exe, &[]);
    journey.until("Seek to map its layer", |j| j.layer(SEEK).is_some());
    journey.until_frame("Seek to draw", |f| frame::changed(f, &before, 0).is_some());

    seek
}
