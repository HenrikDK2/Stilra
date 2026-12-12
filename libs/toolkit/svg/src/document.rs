//! Parsed document: id lookup, stylesheet and viewport.

use crate::{
    color::Rgba,
    css::Stylesheet,
    style::{Style, cascade},
    xml::{self, Element},
};

use std::{cell::OnceCell, collections::HashMap};

pub struct Document<'a> {
    ids: HashMap<&'a str, &'a Element>,
    pub sheet: Stylesheet,
    root: &'a Element,
    gradient_colors: OnceCell<HashMap<&'a str, Rgba>>,
    /// Width and height of the view box, used for percentages in user space.
    pub viewport: (f32, f32),
}

impl<'a> Document<'a> {
    pub fn new(root: &'a Element, viewport: (f32, f32)) -> Self {
        let mut document = Self {
            ids: HashMap::new(),
            sheet: Stylesheet::default(),
            root,
            gradient_colors: OnceCell::new(),
            viewport,
        };

        document.index(root);

        document
    }

    pub fn find(&self, id: &str) -> Option<&'a Element> {
        self.ids.get(id).copied()
    }

    // A stop inherits color through its definition, not the shape using it.
    // Resolve the ancestors once, after all stylesheet rules are available.
    pub fn gradient_color(&self, source: &Element) -> Rgba {
        let colors = self.gradient_colors.get_or_init(|| {
            let mut colors = HashMap::new();
            self.index_gradient_colors(self.root, &Style::default(), &mut colors);
            colors
        });

        source
            .attribute("id")
            .and_then(|id| colors.get(id))
            .copied()
            .unwrap_or(Rgba::BLACK)
    }

    fn index_gradient_colors(
        &self,
        element: &'a Element,
        parent: &Style,
        colors: &mut HashMap<&'a str, Rgba>,
    ) {
        if element.elements().next().is_none() {
            return;
        }

        let (style, _) = cascade(parent, element, &self.sheet);
        if is_gradient(element)
            && let Some(id) = element.attribute("id")
        {
            colors.entry(id).or_insert(style.color);
        }

        for child in element.elements() {
            self.index_gradient_colors(child, &style, colors);
        }
    }

    fn index(&mut self, element: &'a Element) {
        if let Some(id) = element.attribute("id") {
            self.ids.entry(id).or_insert(element);
        }

        if element.name == "style" {
            self.sheet.add(&element.text());
        }

        for child in element.elements() {
            self.index(child);
        }
    }
}

pub fn is_gradient(element: &Element) -> bool {
    matches!(element.name.as_str(), "linearGradient" | "radialGradient")
}

/// Parses the text of an SVG file into its element tree.
pub fn read(source: &str) -> Result<Element, crate::Error> {
    xml::parse(source)
}
