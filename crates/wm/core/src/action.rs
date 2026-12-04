#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Terminal,
    Launcher,
    Focus(Direction),
    Swap(Direction),
    Float,
    Fullscreen,
    CycleLayout { forward: bool },
    Workspace(usize),
    Send(usize),
    Close,
    Exit,
}
impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Self::Terminal => "terminal",
            Self::Launcher => "launcher",
            Self::Focus(_) => "focus",
            Self::Swap(_) => "swap",
            Self::CycleLayout { forward: true } => "layout_next",
            Self::CycleLayout { forward: false } => "layout_previous",
            Self::Float => "float",
            Self::Fullscreen => "fullscreen",
            Self::Workspace(_) => "workspace",
            Self::Send(_) => "send",
            Self::Close => "close",
            Self::Exit => "exit",
        }
    }
}
