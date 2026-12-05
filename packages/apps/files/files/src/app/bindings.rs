use stilra_app::wl::KeyEvent;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Open,
    Back,
    Forward,
    Parent,
    Home,
    EditPath,
    Filter,
    Hidden,
    All,
    Invert,
    Terminal,
    Reload,
    Focus,
    NewWindow,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Binding {
    sym: u32,
    mods: u8,
}

const CTRL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const SUPER: u8 = 8;

pub(super) const BACKSPACE: u32 = 0xff08;
pub(super) const TAB: u32 = 0xff09;
pub(super) const ENTER: u32 = 0xff0d;
pub(super) const ESC: u32 = 0xff1b;
pub(super) const HOME: u32 = 0xff50;
pub(super) const LEFT: u32 = 0xff51;
pub(super) const UP: u32 = 0xff52;
pub(super) const RIGHT: u32 = 0xff53;
pub(super) const DOWN: u32 = 0xff54;
pub(super) const PAGE_UP: u32 = 0xff55;
pub(super) const PAGE_DOWN: u32 = 0xff56;
pub(super) const END: u32 = 0xff57;
const F5: u32 = 0xffc2;
const F6: u32 = 0xffc3;

impl Action {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "open" => Self::Open,
            "back" => Self::Back,
            "forward" => Self::Forward,
            "parent" => Self::Parent,
            "home" => Self::Home,
            "edit-path" => Self::EditPath,
            "filter" => Self::Filter,
            "hidden" => Self::Hidden,
            "select-all" => Self::All,
            "invert" => Self::Invert,
            "terminal" => Self::Terminal,
            "reload" => Self::Reload,
            "focus-next" => Self::Focus,
            "new-window" => Self::NewWindow,
            "close-window" => Self::Close,
            _ => return None,
        })
    }
}

impl Binding {
    pub fn parse(name: &str) -> Option<Self> {
        let mut mods = 0;
        let mut parts = name.split('+').peekable();

        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return Some(Self {
                    sym: symbol(part)?,
                    mods,
                });
            }

            mods |= match part {
                "Ctrl" => CTRL,
                "Alt" => ALT,
                "Shift" => SHIFT,
                "Super" => SUPER,
                _ => return None,
            };
        }

        None
    }

    pub fn event(event: KeyEvent) -> Self {
        let mods = (u8::from(event.mods.ctrl()) * CTRL)
            | (u8::from(event.mods.alt()) * ALT)
            | (u8::from(event.mods.shift()) * SHIFT)
            | (u8::from(event.mods.logo()) * SUPER);
        let sym = match event.sym {
            65..=90 => event.sym + 32,
            0xfe20 => TAB,
            value => value,
        };

        Self { sym, mods }
    }

    pub fn default_action(self) -> Option<Action> {
        Some(match (self.mods, self.sym) {
            (0, ENTER) => Action::Open,
            (0, BACKSPACE) | (ALT, LEFT) => Action::Back,
            (ALT, RIGHT) => Action::Forward,
            (ALT, UP) => Action::Parent,
            (ALT, HOME) => Action::Home,
            (CTRL, 108) => Action::EditPath,
            (CTRL, 102) => Action::Filter,
            (CTRL, 104) => Action::Hidden,
            (CTRL, 97) => Action::All,
            (CTRL, 105) => Action::Invert,
            (3, 116) => Action::Terminal,
            (CTRL, 110) => Action::NewWindow,
            (CTRL, 119) => Action::Close,
            (0, F5) => Action::Reload,
            (0, F6 | TAB) => Action::Focus,
            _ => return None,
        })
    }
}

fn symbol(name: &str) -> Option<u32> {
    Some(match name {
        "Backspace" => BACKSPACE,
        "Tab" => TAB,
        "Enter" => ENTER,
        "Esc" => ESC,
        "Home" => HOME,
        "Left" => LEFT,
        "Up" => UP,
        "Right" => RIGHT,
        "Down" => DOWN,
        "PageUp" => PAGE_UP,
        "PageDown" => PAGE_DOWN,
        "End" => END,
        value if value.starts_with('F') && value.len() > 1 => {
            let function = value[1..].parse::<u32>().ok()?;

            if !(1..=35).contains(&function) {
                return None;
            }

            0xffbd + function
        }
        single if single.len() == 1 => u32::from(single.as_bytes()[0].to_ascii_lowercase()),
        _ => return None,
    })
}
