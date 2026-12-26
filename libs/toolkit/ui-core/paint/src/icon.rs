//! Freedesktop theme icons on a [`Painter`] (feature `icons`). Built-in glyphs
//! are [`Painter::glyph`].

use crate::{Painter, Rect};

pub use stilra_icons_themes::{DEFAULT_THEME, Hold, Icons};

impl Painter<'_> {
    /// Paint a themed symbolic icon in the theme foreground, or return false
    /// while loading or when absent. The square rect sets its logical size.
    ///
    /// ```ignore
    /// painter.symbolic_icon(&mut icons, "network-wired-symbolic", rect, theme.text1);
    /// ```
    pub fn symbolic_icon(
        &mut self,
        icons: &mut Icons,
        name: &str,
        rect: Rect,
        ink: crate::Rgba,
    ) -> bool {
        let scale = self.scale();

        icons.paint_symbolic(
            &mut self.canvas,
            name,
            scale.physical(rect.width) as u32,
            (scale.physical(rect.x), scale.physical(rect.y)),
            ink.into(),
        )
    }

    /// Paint cached source pixels in the center of the square icon rect.
    ///
    /// ```ignore
    /// painter.pixel_icon(&icon, Rect::new(0, 0, 24, 24));
    /// ```
    pub fn pixel_icon(&mut self, icon: &stilra_icons_pixels::PixelIcon, rect: Rect) {
        let scale = self.scale();
        let side = scale.physical(rect.width).clamp(1, 512) as usize;
        icon.with_raster(side as u32, |pixels| {
            self.canvas.draw_premultiplied(
                pixels,
                side,
                side,
                scale.physical(rect.x),
                scale.physical(rect.y),
            );
        });
    }

    /// Theme icon for `app_id`, a `size` square centered in `rect`. Returns
    /// `false` while the icon still loads or when the theme has none; the caller
    /// then draws its fallback (a glyph, for example). Loading is queued in
    /// `icons`; drive it with [`Icons::load_next`] from the app's idle work.
    ///
    /// ```no_run
    /// use stilra_raster::IconKind;
    /// use stilra_ui_core_paint::{Painter, Rect, Rgba, Shapes, icon::Icons};
    ///
    /// let mut icons = Icons::new(stilra_ui_core_paint::icon::DEFAULT_THEME);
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
        let x = rect.x + (rect.width - size) / 2;
        let y = rect.y + (rect.height - size) / 2;

        icons.paint(
            &mut self.canvas,
            app_id,
            wanted,
            1,
            (scale.physical(x), scale.physical(y)),
        )
    }
}
