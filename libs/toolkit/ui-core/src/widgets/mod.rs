//! Widget plumbing shared by the widget library (`stilra-ui`) and the compositor: the painter
//! bundle every widget paints with, caption metrics, the inline banner and the workspace grid.

mod banner;
pub mod caption;
mod text_field;
mod workspace_overview;

/// Inline status banner with tone, icon and lines.
pub use banner::{Banner, BannerColors, BannerLayout, BannerLine, Tone};
pub use caption::{COLLAPSED_LINES, paint_line as paint_caption_line, paint_pill};
/// Caption metrics shared by grid and list views.
pub use caption::{INSET as CAPTION_INSET, LINE as CAPTION_LINE, PAD as CAPTION_PAD};
pub use caption::{STYLE as CAPTION_STYLE, overhang as caption_overhang, wrap_lines};
/// Painter bundle (text, theme, shapes) every widget paints with.
pub use stilra_ui_core_paint::{Brush, Widgets};
/// Single-line text input with caret and selection.
pub use text_field::TextField;
/// Workspace overview grid.
pub use workspace_overview::WorkspaceGrid;
