use crate::{
    Canvas, Cap, Color, FillRule, Mask, Path, Rect,
    path::{Command, Scratch},
};

mod geometry;

/// Built-in interface icons drawn on a 24-unit grid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IconKind {
    /// Number of lit signal arcs; 3 or more lights all of them.
    Wifi(u8),
    WifiOff,
    Ethernet,
    EthernetOff,
    /// VPN connected.
    Vpn,
    VpnOff,
    VpnConnecting,
    ZeroTier,
    Bluetooth,
    VolumeMute,
    VolumeLow,
    VolumeHigh,
    Brightness,
    Bell,
    /// Charge percentage, clamped to 100.
    Battery {
        level: u8,
        charging: bool,
    },
    /// Battery on external power, with space for a plug over the middle.
    BatteryExternal {
        level: u8,
        charging: bool,
    },
    Activity,
    Clock,
    Processor,
    Memory,
    Lock,
    LockOpen,
    Plug,
    Gear,
    Power,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    /// Degrees counterclockwise from down. Use the disclosure constructors.
    ChevronTurn(u8),
    Play,
    Pause,
    Previous,
    Next,
    Moon,
    DoNotDisturb,
    Headphones,
    Speaker,
    Monitor,
    GridLauncher,
    Tile,
    Floating,
    Expand,
    Collapse,
    Check,
    Plus,
    Microphone,
    MicrophoneOff,
    Logout,
    Restart,
    Home,
    Folder,
    File,
    Executable,
    /// Page with a zipper, for archives. Not the menu glyph `Archive`.
    ArchiveFile,
    VideoFile,
    AudioFile,
    ImageFile,
    /// Page with text lines, for documents and source code.
    TextFile,
    Download,
    Picture,
    Trash,
    Drive,
    Phone,
    UsbDrive,
    Camera,
    Search,
    List,
    Minus,
    Close,
    Eject,
    Archive,
    Bookmark,
    Clipboard,
    Copy,
    Cut,
    Edit,
    Keyboard,
    NewFolder,
    NewWindow,
    Pin,
    Properties,
    Run,
    Sort,
    Terminal,
    Window,
    WindowMinimize,
    Pointer,
    Crop,
    Rectangle,
    Ellipse,
    ArrowUpRight,
    Pen,
    Highlighter,
    Text,
    Droplet,
    Pixelate,
    Undo,
    Redo,
    Save,
}

impl IconKind {
    /// Wi-Fi arcs for a signal strength in percent: one per started third.
    pub fn wifi(strength: u8) -> Self {
        Self::Wifi(strength.min(100).div_ceil(34))
    }

    /// Output volume glyph: muted or silent, quiet below half, loud from half up.
    ///
    /// ```
    /// use stilra_raster::IconKind;
    /// assert_eq!(IconKind::volume(40, false), IconKind::VolumeLow);
    /// ```
    pub fn volume(percent: u16, muted: bool) -> Self {
        match percent {
            _ if muted => Self::VolumeMute,
            0 => Self::VolumeMute,
            1..50 => Self::VolumeLow,
            _ => Self::VolumeHigh,
        }
    }
}

/// Side length of the grid that `geometry` draws icons on.
const DESIGN_SIZE: f32 = 24.;

/// Stroke width of outline and dim paths, in design-grid units.
const STROKE_WIDTH: f32 = 1.75;

/// Index of each layer in `Icon::masks`, in compositing order.
const DIM_LAYER: usize = 0;
const OUTLINE_LAYER: usize = 1;
const SOLID_LAYER: usize = 2;

/// Inactive parts of an icon (for example unlit Wi-Fi arcs) are drawn at this
/// fraction of the icon color, applied to every channel including alpha.
const MUTED_NUMERATOR: u32 = 3;
const MUTED_DENOMINATOR: u32 = 10;

/// Icon renderer with a single-entry cache of rasterized masks.
#[derive(Default)]
pub struct Icon {
    /// Coverage per layer, indexed by `DIM_LAYER`, `OUTLINE_LAYER`, `SOLID_LAYER`; empty for
    /// a layer the icon lacks.
    masks: [Mask; 3],
    /// Kind and pixel size the masks were last rasterized for.
    cached: Option<(IconKind, u32)>,
    /// Only for an icon that changed, which may be turning. The others are drawn once.
    drawing: Option<Box<Drawing>>,
}

/// Buffers to rasterize one icon after the other with.
#[derive(Default)]
struct Drawing {
    outline: Path,
    solid: Path,
    dim: Path,
    scratch: Option<Box<Scratch>>,
}

impl Icon {
    pub fn draw(canvas: &mut Canvas<'_>, kind: IconKind, rect: Rect, color: Color) {
        let mut icon = std::mem::take(&mut canvas.icons);
        icon.paint(canvas, kind, rect, color);
        canvas.icons = icon;
    }

    /// Keep this renderer across frames when the panel borrows a new buffer.
    pub fn paint(&mut self, canvas: &mut Canvas<'_>, kind: IconKind, rect: Rect, color: Color) {
        let size = rect.width.min(rect.height);

        if size == 0
            || canvas.clip.intersect(rect).width == 0
            || canvas.clip.intersect(rect).height == 0
        {
            return;
        }

        self.prepare(kind, size);

        // Center the square icon inside the requested rectangle.
        let x = rect.x.saturating_add_unsigned((rect.width - size) / 2);
        let y = rect.y.saturating_add_unsigned((rect.height - size) / 2);

        let layers = [
            (DIM_LAYER, muted(color)),
            (OUTLINE_LAYER, color),
            (SOLID_LAYER, color),
        ];

        for (layer, ink) in layers {
            if self.masks[layer].width > 0 {
                canvas.composite(&self.masks[layer], x, y, ink);
            }
        }
    }

    /// Horizontal bounds of icon coverage, in pixels within its square.
    pub fn ink_span(&mut self, kind: IconKind, size: u32, minimum: u8) -> std::ops::Range<i32> {
        if size == 0 {
            return 0..0;
        }

        self.prepare(kind, size);
        let mut left = size as i32;
        let mut right = 0;

        for mask in &self.masks {
            if let Some(span) = mask.horizontal_ink(minimum) {
                left = left.min(span.start);
                right = right.max(span.end);
            }
        }

        left.min(right)..right
    }

    fn prepare(&mut self, kind: IconKind, size: u32) {
        if self.cached != Some((kind, size)) {
            self.rasterize(kind, size);
            self.cached = Some((kind, size));
        }
    }

    /// Rebuild the paths for `kind` and rasterize each non-empty layer at
    /// `size` x `size` pixels.
    fn rasterize(&mut self, kind: IconKind, size: u32) {
        let mut drawing = self.drawing.take().unwrap_or_default();
        let Drawing {
            outline,
            solid,
            dim,
            scratch,
        } = &mut *drawing;
        outline.clear();
        solid.clear();
        dim.clear();
        geometry::build(kind, outline, solid, dim);

        let scale = size as f32 / DESIGN_SIZE;
        let layers = [
            (DIM_LAYER, dim),
            (OUTLINE_LAYER, outline),
            (SOLID_LAYER, solid),
        ];

        for (layer, path) in layers {
            let mask = &mut self.masks[layer];

            if path.commands.is_empty() {
                *mask = Mask::default();
                continue;
            }

            mask.resize(size as usize, size as usize);
            scale_path(path, scale);
            mask.scratch = scratch.take();

            if layer == SOLID_LAYER {
                mask.fill(path, FillRule::NonZero);
            } else {
                mask.stroke(path, STROKE_WIDTH * scale, Cap::Round);
            }

            *scratch = mask.scratch.take();
        }

        if self.cached.is_some() {
            self.drawing = Some(drawing);
        }
    }
}

/// Scale every channel of `color`, alpha included, to the muted fraction.
fn muted(color: Color) -> Color {
    let channels = color
        .0
        .to_be_bytes()
        .map(|value| (u32::from(value) * MUTED_NUMERATOR / MUTED_DENOMINATOR) as u8);

    Color(u32::from_be_bytes(channels))
}

/// Multiply every coordinate of `path` by `scale`.
fn scale_path(path: &mut Path, scale: f32) {
    let scale_point = |x: &mut f32, y: &mut f32| {
        *x *= scale;
        *y *= scale;
    };

    for command in &mut path.commands {
        match command {
            Command::Move(x, y) | Command::Line(x, y) => scale_point(x, y),
            Command::Quad(control_x, control_y, x, y) => {
                scale_point(control_x, control_y);
                scale_point(x, y);
            }
            Command::Cubic(first_x, first_y, second_x, second_y, x, y) => {
                scale_point(first_x, first_y);
                scale_point(second_x, second_y);
                scale_point(x, y);
            }
            Command::Close => {}
        }
    }
}

#[test]
fn an_icon_drawn_once_keeps_only_its_coverage() {
    let draw = |icon: &mut Icon, kind| {
        let mut pixels = [0; 32 * 32];
        let mut canvas = Canvas::new(&mut pixels, 32, 32, 32);
        icon.paint(&mut canvas, kind, Rect::new(0, 0, 20, 20), Color(!0));
        pixels
    };
    let mut reused = Icon::default();
    let kinds = [IconKind::Wifi(1), IconKind::Folder, IconKind::Wifi(3)];

    for (changes, kind) in kinds.into_iter().enumerate() {
        let mut once = Icon::default();
        assert_eq!(draw(&mut reused, kind), draw(&mut once, kind), "{kind:?}");
        assert!(once.drawing.is_none() && once.masks.iter().all(|mask| mask.scratch.is_none()));
        assert_eq!(reused.drawing.is_some(), changes > 0);
    }
}
