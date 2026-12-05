use crate::{Painter, Text, Theme};

/// What a widget paints with: the surface painter, the shared text cache and
/// the theme tokens. Borrows only; build one per frame or per widget group.
///
/// ```
/// use stilra_ui::{Brush, Look, Painter, Shapes, Text};
///
/// let look = Look::parse("");
/// let mut text = Text::from_look(&look);
/// let mut shapes = Shapes::default();
/// let mut pixels = vec![0; 16 * 16];
/// let mut painter = Painter::new(&mut pixels, (16, 16), 1, &mut shapes);
/// let brush = Brush::new(&mut painter, &mut text, &look.theme);
/// assert_eq!(brush.theme.accent, look.theme.accent);
/// ```
pub struct Brush<'a, 'p> {
    pub painter: &'a mut Painter<'p>,
    pub text: &'a mut Text,
    pub theme: &'a Theme,
}

impl<'a, 'p> Brush<'a, 'p> {
    pub fn new(painter: &'a mut Painter<'p>, text: &'a mut Text, theme: &'a Theme) -> Self {
        Self {
            painter,
            text,
            theme,
        }
    }
}
