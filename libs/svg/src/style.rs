//! Presentation properties: cascade of attributes, stylesheet rules and `style`.

use crate::{
    color::{self, Rgba},
    css::{self, Stylesheet},
    scanner::length,
    xml::Element,
};

use stilra_raster::{Cap, FillRule};

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    None,
    /// The inherited `color` property.
    Current,
    Color(Rgba),
    /// Gradient referenced by id.
    Server(String),
}

/// Inherited properties.
#[derive(Clone)]
pub struct Style {
    pub fill: Paint,
    pub stroke: Paint,
    pub fill_opacity: f32,
    pub stroke_opacity: f32,
    pub fill_rule: FillRule,
    pub stroke_width: f32,
    pub line_cap: Cap,
    pub color: Rgba,
    pub visible: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: Paint::Color(Rgba::BLACK),
            stroke: Paint::None,
            fill_opacity: 1.,
            stroke_opacity: 1.,
            fill_rule: FillRule::NonZero,
            stroke_width: 1.,
            line_cap: Cap::Butt,
            color: Rgba::BLACK,
            visible: true,
        }
    }
}

/// Properties that do not inherit.
pub struct Own {
    pub opacity: f32,
    pub hidden: bool,
    pub clip_path: Option<String>,
    pub filtered: bool,
}

/// Attributes that may carry a presentation property.
const PRESENTATION: &[&str] = &[
    "fill",
    "stroke",
    "fill-opacity",
    "stroke-opacity",
    "fill-rule",
    "stroke-width",
    "stroke-linecap",
    "color",
    "visibility",
    "opacity",
    "display",
    "clip-path",
    "filter",
];

/// Computes an element's style from its parent's.
pub fn cascade(parent: &Style, element: &Element, sheet: &Stylesheet) -> (Style, Own) {
    let mut style = parent.clone();
    let mut own = Own {
        opacity: 1.,
        hidden: false,
        clip_path: None,
        filtered: false,
    };

    let attributes = element
        .attributes
        .iter()
        .filter(|(name, _)| PRESENTATION.contains(&name.as_str()))
        .cloned();
    let inline = element
        .attribute("style")
        .map(css::declarations)
        .unwrap_or_default();

    // Later sources win: attributes, then rules, then the style attribute.
    for (name, value) in attributes.chain(sheet.matching(element)).chain(inline) {
        apply(&mut style, &mut own, &name, &value);
    }

    (style, own)
}

fn apply(style: &mut Style, own: &mut Own, name: &str, value: &str) {
    match name {
        "fill" => set(&mut style.fill, paint(value)),
        "stroke" => set(&mut style.stroke, paint(value)),
        "fill-opacity" => set(&mut style.fill_opacity, opacity(value)),
        "stroke-opacity" => set(&mut style.stroke_opacity, opacity(value)),
        "fill-rule" => set(&mut style.fill_rule, fill_rule(value)),
        "stroke-width" => set(&mut style.stroke_width, length(value)),
        "stroke-linecap" => set(&mut style.line_cap, line_cap(value)),
        "color" => set(&mut style.color, color::parse(value)),
        "visibility" => style.visible = value != "hidden" && value != "collapse",
        "opacity" => set(&mut own.opacity, opacity(value)),
        "display" => own.hidden = value == "none",
        "clip-path" => own.clip_path = reference(value),
        "filter" => own.filtered = value != "none",
        _ => {}
    }
}

/// Keeps the old value when the new one failed to parse.
fn set<T>(target: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *target = value;
    }
}

fn paint(value: &str) -> Option<Paint> {
    let value = value.trim();

    match value {
        "none" => Some(Paint::None),
        "currentColor" => Some(Paint::Current),
        _ if value.starts_with("url(") => reference(value).map(Paint::Server),
        _ => color::parse(value).map(Paint::Color),
    }
}

/// Extracts `id` from `url(#id)`; `none` and other forms give `None`.
fn reference(value: &str) -> Option<String> {
    let inner = value.trim().strip_prefix("url(")?;
    let end = inner.find(')')?;
    let id = inner[..end]
        .trim()
        .trim_matches(['"', '\''])
        .strip_prefix('#')?;

    Some(id.to_owned())
}

pub fn opacity(value: &str) -> Option<f32> {
    let value = value.trim();

    let number = match value.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f32>().ok()? / 100.,
        None => value.parse::<f32>().ok()?,
    };

    Some(number.clamp(0., 1.))
}

fn fill_rule(value: &str) -> Option<FillRule> {
    match value {
        "evenodd" => Some(FillRule::EvenOdd),
        "nonzero" => Some(FillRule::NonZero),
        _ => None,
    }
}

/// `square` caps are drawn butt: the rasterizer offers round and butt only.
fn line_cap(value: &str) -> Option<Cap> {
    match value {
        "round" => Some(Cap::Round),
        "butt" | "square" => Some(Cap::Butt),
        _ => None,
    }
}
