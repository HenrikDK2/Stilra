//! Plain data the compositor reports and the inputs and settings a case gives it.

use std::path::PathBuf;

/// Boot settings; [`Default`] is one 1920x1080 output at 120 Hz with animations off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub size: (i32, i32),
    pub refresh: u32,
    /// Compositor config text (the product's syntax).
    pub config: String,
    /// Headless outputs side by side, each `size`; names `WM-1`, `WM-2`, ...
    pub outputs: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: (1920, 1080),
            refresh: 120,
            config: "animations {\n enabled = no\n}\n".into(),
            outputs: 1,
        }
    }
}

/// A mapped toplevel as the compositor lays it out, in output pixels `[x, y, w, h]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: u32,
    pub app_id: Option<String>,
    pub title: String,
    /// Tile including the border; `None` while not laid out (another workspace).
    pub rect: Option<[i32; 4]>,
    /// Client content inside the border.
    pub content: Option<[i32; 4]>,
    /// What this frame draws: the animated tile while an animation runs, else `rect`.
    pub drawn: Option<[i32; 4]>,
    /// Opacity this frame draws, in percent.
    pub opacity: u8,
    pub floating: bool,
    pub workspace: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationState {
    /// Running window animations: `(window id, kind)`, kind such as `"open"`.
    pub tracks: Vec<(u32, &'static str)>,
    /// Any animation runs: window tracks, close ghosts, fades, previews, overview.
    pub running: bool,
    /// Nothing runs and no damage waits for a frame: the presented frame is final.
    pub settled: bool,
}

/// One input event. Positions are output pixels (whole pixels reach the device).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// A key (evdev code) on the keyboard; modifiers are keys too.
    Key {
        code: u32,
        down: bool,
    },
    /// Absolute pointer motion.
    PointerTo {
        x: f64,
        y: f64,
    },
    /// A pointer button (evdev code, 272 = left).
    Button {
        code: u32,
        down: bool,
    },
    /// Wheel notches on the pointer (evdev `REL_WHEEL`: positive scrolls up).
    Wheel {
        notches: i32,
    },
    TouchDown {
        slot: u32,
        x: f64,
        y: f64,
    },
    TouchMotion {
        slot: u32,
        x: f64,
        y: f64,
    },
    TouchUp {
        slot: u32,
    },
}

/// A mapped layer surface (launcher, panel, notification), in output pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerInfo {
    pub id: u32,
    pub namespace: String,
    /// `[x, y, w, h]` once the compositor placed it.
    pub rect: Option<[i32; 4]>,
}

/// One output frame, `width * height` pixels in BGRA byte order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}

impl Frame {
    /// `[red, green, blue]` at `(column, row)`.
    pub fn rgb(&self, column: usize, row: usize) -> [u8; 3] {
        assert!(
            column < self.width && row < self.height,
            "pixel ({column}, {row}) outside frame"
        );
        let at = (row * self.width + column) * 4;
        let [blue, green, red, _] = self.bgra[at..at + 4] else {
            unreachable!("a pixel is four bytes")
        };

        [red, green, blue]
    }
}

/// The lock client a supervised lock recovery starts: the program, its arguments and
/// environment changes, and the files its output goes to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockRecovery {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub env_remove: Vec<String>,
    pub stdout: Option<PathBuf>,
    pub stderr: Option<PathBuf>,
}

impl LockRecovery {
    /// The command it describes, ready to hand to the compositor's supervisor.
    pub fn command(&self) -> std::process::Command {
        let mut command = std::process::Command::new(&self.program);
        command.args(&self.args).envs(self.env.iter().cloned());

        for key in &self.env_remove {
            command.env_remove(key);
        }

        let file = |path: &PathBuf| std::fs::File::create(path).expect("lock recovery log");

        if let Some(path) = &self.stdout {
            command.stdout(file(path));
        }

        if let Some(path) = &self.stderr {
            command.stderr(file(path));
        }

        command
    }
}

/// One recorded compositor profile event: its name and arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub name: String,
    pub args: [u64; 4],
}
