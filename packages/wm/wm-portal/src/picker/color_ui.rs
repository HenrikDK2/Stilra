//! Color pick overlay state: the frozen capture of the output, the cursor and
//! the sampled pixels. Drawing is the generic loupe widget.
use super::{
    keys::Reply,
    ui::{
        input::{Key, Pointer},
        painter::Painter,
    },
};

use stilra_image::Image;
use stilra_keymap::keysyms::ESCAPE;
use stilra_ui::{
    Rgba,
    widgets::{CELLS, Loupe},
};

pub struct ColorUi {
    /// The output as it was when the pick opened; `None` until wm delivered it.
    frame: Option<Image>,
    /// Overlay size in logical pixels.
    width: i32,
    height: i32,
    cursor: Option<(i32, i32)>,
}

impl ColorUi {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            frame: None,
            width,
            height,
            cursor: None,
        }
    }

    pub fn set_frame(&mut self, frame: Image) {
        self.frame = Some(frame);
    }

    /// Esc cancels.
    pub fn key(&mut self, key: &Key) -> Reply {
        if key.sym == ESCAPE {
            Reply::Cancel
        } else {
            Reply::None
        }
    }

    /// Motion moves the loupe; a click picks the pixel under it.
    pub fn pointer(&mut self, event: Pointer) -> Reply {
        match event {
            Pointer::Move(x, y) => {
                self.cursor = Some((x, y));

                Reply::Redraw
            }
            Pointer::Down(x, y) if self.frame.is_some() => {
                self.cursor = Some((x, y));

                Reply::Share
            }
            Pointer::Leave => {
                self.cursor = None;

                Reply::Redraw
            }
            _ => Reply::None,
        }
    }

    /// The frame pixel under overlay position (`x`, `y`), clamped to the frame.
    fn pixel(&self, x: i32, y: i32) -> Option<Rgba> {
        let frame = self.frame.as_ref()?;
        let column = scaled(x, frame.width, self.width);
        let row = scaled(y, frame.height, self.height);
        let argb = *frame.pixels.get(row * frame.width + column)?;

        Some(Rgba::opaque(
            (argb >> 16) as u8,
            (argb >> 8) as u8,
            argb as u8,
        ))
    }

    /// The picked color, once a frame and a cursor exist.
    pub fn picked(&self) -> Option<Rgba> {
        let (x, y) = self.cursor?;

        self.pixel(x, y)
    }

    /// The loupe at the cursor; nothing before the frame arrives.
    pub fn paint(&self, painter: &mut Painter<'_>) {
        let Some((x, y)) = self.cursor else {
            return;
        };

        let Some(center) = self.pixel(x, y) else {
            return;
        };

        let grid = self.grid(x, y);
        let at = Loupe::place((x, y), (self.width, self.height));

        Loupe::new(at, &grid, &center.to_string(), center).paint(&mut painter.brush());
    }

    /// `CELLS` x `CELLS` frame pixels around the cursor; outside the frame is black.
    fn grid(&self, x: i32, y: i32) -> Vec<Rgba> {
        let Some(frame) = &self.frame else {
            return Vec::new();
        };

        let center_column = scaled(x, frame.width, self.width) as i32;
        let center_row = scaled(y, frame.height, self.height) as i32;
        let half = CELLS / 2;
        let mut grid = Vec::with_capacity((CELLS * CELLS) as usize);

        for row in center_row - half..=center_row + half {
            for column in center_column - half..=center_column + half {
                let inside = (0..frame.width as i32).contains(&column)
                    && (0..frame.height as i32).contains(&row);
                let argb = if inside {
                    frame.pixels[row as usize * frame.width + column as usize]
                } else {
                    0
                };

                grid.push(Rgba::opaque(
                    (argb >> 16) as u8,
                    (argb >> 8) as u8,
                    argb as u8,
                ));
            }
        }

        grid
    }
}

/// `position` of `overlay` logical pixels mapped onto `frame` pixels.
fn scaled(position: i32, frame: usize, overlay: i32) -> usize {
    let overlay = overlay.max(1) as i64;
    let mapped = i64::from(position.max(0)) * frame as i64 / overlay;

    (mapped as usize).min(frame.saturating_sub(1))
}
