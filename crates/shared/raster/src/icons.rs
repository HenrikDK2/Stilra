use crate::{Canvas, Cap, Color, FillRule, Mask, Path, Rect, path::Command};

mod geometry;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IconKind {
    Wifi(u8),
    WifiOff,
    Ethernet,
    EthernetOff,
    Vpn,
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
    Lock,
    Gear,
    Power,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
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
}

#[derive(Default)]
pub struct Icon {
    masks: [Mask; 3],
    cached: Option<(IconKind, u32)>,
    outline: Path,
    solid: Path,
    dim: Path,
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
        if self.cached != Some((kind, size)) {
            self.outline.clear();
            self.solid.clear();
            self.dim.clear();
            geometry::build(kind, &mut self.outline, &mut self.solid, &mut self.dim);
            let scale = size as f32 / 24.;
            for (index, path) in [&mut self.dim, &mut self.outline, &mut self.solid]
                .into_iter()
                .enumerate()
            {
                if path.commands.is_empty() {
                    continue;
                }
                let mask = &mut self.masks[index];
                mask.resize(size as usize, size as usize);
                scale_path(path, scale);
                if index == 2 {
                    mask.fill(path, FillRule::NonZero);
                } else {
                    mask.stroke(path, 1.75 * scale, Cap::Round);
                }
            }
            self.cached = Some((kind, size));
        }
        let x = rect.x.saturating_add_unsigned((rect.width - size) / 2);
        let y = rect.y.saturating_add_unsigned((rect.height - size) / 2);
        let muted = Color(u32::from_be_bytes(
            color
                .0
                .to_be_bytes()
                .map(|value| (u32::from(value) * 3 / 10) as u8),
        ));
        for (index, (path, ink)) in [
            (&self.dim, muted),
            (&self.outline, color),
            (&self.solid, color),
        ]
        .into_iter()
        .enumerate()
        {
            if !path.commands.is_empty() {
                canvas.composite(&self.masks[index], x, y, ink);
            }
        }
    }
}

fn scale_path(path: &mut Path, scale: f32) {
    let scale_point = |x: &mut f32, y: &mut f32| {
        *x *= scale;
        *y *= scale;
    };
    for command in &mut path.commands {
        match command {
            Command::Move(x, y) | Command::Line(x, y) => scale_point(x, y),
            Command::Quad(cx, cy, x, y) => {
                scale_point(cx, cy);
                scale_point(x, y);
            }
            Command::Cubic(ax, ay, bx, by, x, y) => {
                scale_point(ax, ay);
                scale_point(bx, by);
                scale_point(x, y);
            }
            Command::Close => {}
        }
    }
}
