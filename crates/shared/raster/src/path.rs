#[derive(Default, Debug)]
pub struct Path {
    pub(crate) commands: Vec<Command>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.commands.clear();
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::Move(x, y));
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(Command::Line(x, y));
    }

    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.commands.push(Command::Quad(cx, cy, x, y));
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn cubic_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.commands.push(Command::Cubic(a, b, c, d, x, y));
    }

    pub fn close(&mut self) {
        self.commands.push(Command::Close);
    }
}

#[derive(Clone, Copy)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

#[derive(Default)]
pub struct Mask {
    pub(crate) temp: Vec<u8>,
    pub(crate) sums: Vec<u64>,
    pub(crate) stroke: crate::stroke::Stroke,
    pub(crate) scan: crate::scan::Scan,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Mask {
    pub fn resize(&mut self, width: usize, height: usize) {
        self.pixels.resize(width * height, 0);
        self.width = width;
        self.height = height;
    }

    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height],
            scan: Default::default(),
            stroke: Default::default(),
            ..Default::default()
        }
    }

    pub fn fill(&mut self, path: &Path, rule: FillRule) {
        self.scan
            .fill(path, rule, self.width, self.height, &mut self.pixels);
    }
}
