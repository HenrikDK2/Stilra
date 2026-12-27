use crate::Brush;
use stilra_ui_controls::widgets::{Badge, Button, Kind};
use stilra_ui_dialogs::widgets::Modal;
mod crop_frame;
mod image_view;
mod loupe;
mod preview_tile;
#[cfg(feature = "icons")]
mod window_previews;
mod workspace_preview;
/// Selection outline with resize handles and a pixel readout.
pub use crop_frame::CropFrame;
/// Image sequence view with zoom, transition and controls.
pub use image_view::{
    Control as ImageControl, ImageInput, ImageMotion, ImageSource, ImageView,
    Layout as ImageLayout, Picture, TransitionStyle,
};
/// Magnifier with pixel grid and color readout.
pub use loupe::{CELLS, Loupe};
/// Selectable thumbnail tile with one caption.
pub use preview_tile::PreviewTile;
#[cfg(feature = "icons")]
/// Window preview strip with close and select actions.
pub use window_previews::{PreviewAction, WindowPreviews};
/// Miniature workspace with window outlines.
pub use workspace_preview::WorkspacePreview;
