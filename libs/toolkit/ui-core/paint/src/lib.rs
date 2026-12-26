//! Software painting, geometry, font layout and the widget brush.
mod brush;
pub use brush::{Brush, Widgets};
#[cfg(feature = "icons")]
pub mod icon;
pub mod painter;
mod rect;
mod shadow;
mod shapes;
pub mod text;
pub use painter::{Painter, image_bounds, wash, wash_outside};
pub use rect::Rect;
pub use shadow::BoxShadow;
pub use shapes::Shapes;
pub use stilra_color::Rgba;
pub use stilra_color::Theme;
pub use stilra_raster::{IconKind, Pyramid, Region};
pub use stilra_scale::Scale;
pub use text::Text;
pub mod thumb;
