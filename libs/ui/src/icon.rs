//! Freedesktop theme icons on a [`Painter`] (feature `icons`). Built-in glyphs
//! are [`Painter::glyph`].

use crate::{Painter, Rect};

pub use stilra_icons::{DEFAULT_THEME, Icons};

impl Painter<'_> {
    /// Theme icon for `app_id`, a `size` square centered in `rect`. Returns
    /// `false` while the icon still loads or when the theme has none; the caller
    /// then draws its fallback (a glyph, for example). Loading is queued in
    /// `icons`; drive it with [`Icons::load_next`] from the app's idle work.
    ///
    /// ```no_run
    /// use stilra_raster::IconKind;
    /// use stilra_ui::{Painter, Rect, Rgba, Shapes, icon::Icons};
    ///
    /// let mut icons = Icons::new(stilra_ui::icon::DEFAULT_THEME);
    /// let mut shapes = Shapes::default();
    /// let mut pixels = vec![0; 44 * 44];
    /// let mut painter = Painter::new(&mut pixels, (44, 44), 1, &mut shapes);
    /// let tile = Rect::new(0, 0, 44, 44);
    ///
    /// if !painter.app_icon(&mut icons, "firefox", tile, 32) {
    ///     painter.glyph(0, IconKind::GridLauncher, tile, 20, Rgba::opaque(255, 255, 255));
    /// }
    /// ```
    pub fn app_icon(&mut self, icons: &mut Icons, app_id: &str, rect: Rect, size: i32) -> bool {
        let scale = self.scale();
        let wanted = scale.physical(size) as u32;
        let square = rect.place(size, size, 0.5, 0.5).scaled(scale);

        let Some(raster) = icons.get(app_id, wanted, 1) else {
            return false;
        };

        let extent = raster.side as usize;

        self.canvas
            .draw_premultiplied(&raster.pixels, extent, extent, square.x, square.y);

        true
    }
}
