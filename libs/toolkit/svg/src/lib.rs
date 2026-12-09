//! Static SVG rendering for icons: paths with every command, basic shapes, fill and
//! stroke with opacity, gradients, transforms, groups, `use`, clip paths and the simple
//! CSS found in icon themes. Scripts, text, images, filters, masks, patterns and dashes
//! are ignored; elements with a `filter` are skipped.

#![forbid(unsafe_code)]

mod arc;
mod color;
mod css;
mod document;
mod geometry;
mod gradient;
mod pathdata;
mod pixmap;
mod render;
mod scanner;
mod shape;
mod style;
mod transform;
mod xml;

pub use pixmap::Pixmap;

/// Static description of why rendering failed.
pub type Error = &'static str;

/// Largest accepted output edge in pixels.
const MAX_EDGE: u32 = 4096;
/// Largest accepted source size in bytes.
const MAX_SOURCE: usize = 8 << 20;

/// Renders `source` scaled to fit `width` by `height`, centered, over transparency.
pub fn render(source: &str, width: u32, height: u32) -> Result<Pixmap, Error> {
    if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
        return Err("unsupported output size");
    }

    if source.len() > MAX_SOURCE {
        return Err("svg too large");
    }

    let root = document::read(source)?;

    if root.name != "svg" {
        return Err("not an svg document");
    }

    let view = view_box(&root).ok_or("svg has no usable size")?;
    let document = document::Document::new(&root, (view[2], view[3]));
    let scale = (width as f32 / view[2]).min(height as f32 / view[3]);
    let offset_x = (width as f32 - view[2] * scale) / 2. - view[0] * scale;
    let offset_y = (height as f32 - view[3] * scale) / 2. - view[1] * scale;
    let matrix = transform::Matrix::new(scale, 0., 0., scale, offset_x, offset_y);

    let (style, _) = style::cascade(&style::Style::default(), &root, &document.sheet);
    let mut pixmap = Pixmap::new(width, height);
    let mut renderer = render::Renderer::new(&document, width, height);
    renderer.children(&root, matrix, &style, &mut pixmap);

    if renderer.exhausted() {
        return Err("svg too complex");
    }

    Ok(pixmap)
}

/// `[x, y, width, height]` of the view box, falling back to the width and height.
fn view_box(root: &xml::Element) -> Option<[f32; 4]> {
    let from_attribute = root
        .attribute("viewBox")
        .map(scanner::numbers)
        .and_then(|values| <[f32; 4]>::try_from(values).ok());

    let view = from_attribute.or_else(|| {
        let size = |name| root.attribute(name).and_then(scanner::length);

        Some([0., 0., size("width")?, size("height")?])
    })?;

    (view[2] > 0. && view[3] > 0.).then_some(view)
}
