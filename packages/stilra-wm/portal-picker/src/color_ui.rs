//! Color pick overlay state: the frozen capture of the output, the cursor and
//! the sampled pixels. Drawing is the generic loupe widget.
use super::{
    keys::Reply,
    ui::input::{Key, Pointer},
};

use stilra_image_api::Image;
use stilra_keymap::keysyms::ESCAPE;
use stilra_ui::{
    Brush, Rgba,
    widgets::{CELLS, Loupe},
};

pub struct ColorUi {
    /// The output as it was when the pick opened; `None` until wm delivered it.
    frame: Option<Image>,
    /// Overlay size in logical pixels.
    width: i32,
    height: i32,
    cursor: Option<(f64, f64)>,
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
    pub fn position(&mut self, x: f64, y: f64, pick: bool) -> Reply {
        self.cursor = Some((x, y));
        if pick && self.frame.is_some() {
            Reply::Share
        } else {
            Reply::Redraw
        }
    }

    pub fn pointer(&mut self, event: Pointer) -> Reply {
        match event {
            Pointer::Leave => {
                self.cursor = None;

                Reply::Redraw
            }
            _ => Reply::None,
        }
    }

    /// The frame pixel under overlay position (`x`, `y`), clamped to the frame.
    fn pixel(&self, x: f64, y: f64) -> Option<Rgba> {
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
    pub fn paint(&self, brush: &mut Brush) {
        let Some((x, y)) = self.cursor else {
            return;
        };

        let Some(center) = self.pixel(x, y) else {
            return;
        };

        let grid = self.grid(x, y);
        let at = Loupe::place((x as i32, y as i32), (self.width, self.height));

        Loupe::new(at, &grid, &center.to_string(), center).paint(brush);
    }

    /// `CELLS` x `CELLS` frame pixels around the cursor; outside the frame is black.
    fn grid(&self, x: f64, y: f64) -> Vec<Rgba> {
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
fn scaled(position: f64, frame: usize, overlay: i32) -> usize {
    let mapped = (position.max(0.) * frame as f64 / f64::from(overlay.max(1))).floor();

    (mapped as usize).min(frame.saturating_sub(1))
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn fractional_pointer_hits_odd_columns_and_rows() {
    let mut color = ColorUi::new(2, 2);
    color.set_frame(Image {
        width: 4,
        height: 4,
        pixels: (0..16).map(|i| 0xff000000 + i).collect(),
    });
    for (x, y, expected) in [
        (0.5, 0.5, 5),
        (0.49, 1.5, 12),
        (2., -0.2, 3),
        (1.99, 1.99, 15),
    ] {
        color.position(x, y, true);
        assert_eq!(color.picked(), Some(Rgba::opaque(0, 0, expected)));
        assert_eq!(
            color.grid(x, y)[(CELLS * CELLS / 2) as usize],
            color.picked().unwrap()
        );
    }
}
