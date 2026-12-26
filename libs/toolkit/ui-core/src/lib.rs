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
//!
//! Layout rectangles can be shared directly with the paint library.
//! ```
//! use stilra_ui_core_paint::Rect;
//! let tile: stilra_ui_core::Rect = Rect::new(3, 5, 8, 6);
//! assert_eq!(tile.right(), 11);
//! ```

pub mod damage;
pub mod grid;
pub mod interact;
mod region_selection;
pub use region_selection::RegionSelection;
pub mod retained;
pub mod scroll;
pub mod widgets;

pub use damage::Damage;
pub use grid::ViewportGrid;
pub use stilra_ui_core_paint::*;
mod text_edit;
pub use text_edit::{Caret, FieldPointer, TextEdit, TextStorage};
pub use text_edit::{EditDirection, EditSelection, EditUnit};
