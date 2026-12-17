//! Stilra GUI toolkit: geometry, damage, theme, painting, text and icons for
//! software-rendered Wayland surfaces. Apps own their loops and buffers; the
//! optional `timed` feature supplies a pollable deadline for indicators.
//!
//! This crate holds the widgets and re-exports `stilra-ui-core` (painter, text, interaction),
//! so app import paths cover both.
//!
//! A surface keeps a [`Shapes`] cache and shares one [`Text`] cache with its
//! other surfaces; each frame builds a [`Painter`] over the buffer:
//!
//! ```
//! use stilra_ui::{Theme, Painter, Rect, Shapes, Text, text::Style};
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

pub mod widgets;

pub use stilra_ui_core::*;
