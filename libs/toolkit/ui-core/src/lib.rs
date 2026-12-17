//! Stilra GUI toolkit core: geometry, damage, theme, painting, text and icons for
//! software-rendered Wayland surfaces. Apps own their loops and buffers; the
//! optional `timed` feature supplies a pollable deadline for indicators. Compositor-side crates
//! depend on this crate alone; `stilra-ui` adds the widget library on top and re-exports it.
//!
//! A surface keeps a [`Shapes`] cache and shares one [`Text`] cache with its
//! other surfaces; each frame builds a [`Painter`] over the buffer:
//!
//! ```
//! use stilra_ui_core::{Theme, Painter, Rect, Shapes, Text, text::Style};
//!
//! let theme = Theme::default();
//! let mut text = Text::new("Inter", "Noto Sans Mono");
//! let mut shapes = Shapes::default();
//! let mut pixels = vec![0; 160 * 48];
//!
//! let mut painter = Painter::new(&mut pixels, (160, 48), 1, &mut shapes);
//! let button = Rect::new(8, 8, 144, 32);
//! painter.fill(button, 10, theme.card);
//! painter.label(&mut text, "Share screen", Style::new(13, 600), button, theme.text1);
//! ```

pub mod damage;
pub mod grid;
#[cfg(feature = "icons")]
pub mod icon;
pub mod interact;
pub mod painter;
mod rect;
mod region_selection;
pub use region_selection::RegionSelection;
pub mod retained;
pub mod scroll;
mod shadow;
mod shapes;
pub mod text;
pub mod widgets;

pub use damage::Damage;
pub use grid::ViewportGrid;
pub use painter::{Painter, image_bounds, wash, wash_outside};
pub use rect::Rect;
pub use shadow::BoxShadow;
pub use shapes::Shapes;
pub use stilra_color::Rgba;
pub use stilra_color::Theme;
pub use stilra_raster::{IconKind, Pyramid, Region};
pub use stilra_scale::Scale;
pub use text::Text;
pub use widgets::{Brush, Widgets};
mod text_edit;
pub use text_edit::{Caret, FieldPointer, TextEdit, TextStorage};
pub use text_edit::{EditDirection, EditSelection, EditUnit};
