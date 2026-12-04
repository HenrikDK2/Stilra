//! Parsed document: id lookup, stylesheet and viewport.

use crate::{
    css::Stylesheet,
    xml::{self, Element},
};

use std::collections::HashMap;

pub struct Document<'a> {
    ids: HashMap<&'a str, &'a Element>,
    pub sheet: Stylesheet,
    /// Width and height of the view box, used for percentages in user space.
    pub viewport: (f32, f32),
}

impl<'a> Document<'a> {
    pub fn new(root: &'a Element, viewport: (f32, f32)) -> Self {
        let mut document = Self {
            ids: HashMap::new(),
            sheet: Stylesheet::default(),
            viewport,
        };

        document.index(root);

        document
    }

    pub fn find(&self, id: &str) -> Option<&'a Element> {
        self.ids.get(id).copied()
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

/// Parses the text of an SVG file into its element tree.
pub fn read(source: &str) -> Result<Element, crate::Error> {
    xml::parse(source)
}
