//! Minimal XML reader: elements, attributes, text, comments, CDATA and entities.

use crate::Error;

const MAX_DEPTH: usize = 64;

pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Node>,
}

pub enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            Node::Text(_) => None,
        })
    }

    /// Concatenated text of direct children.
    pub fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|node| match node {
                Node::Text(text) => Some(text.as_str()),
                Node::Element(_) => None,
            })
            .collect()
    }

    /// Id of the element a `href` or `xlink:href` attribute points at.
    pub fn reference(&self) -> Option<&str> {
        self.attribute("href")
            .or_else(|| self.attribute("xlink:href"))?
            .strip_prefix('#')
    }
}

pub fn parse(source: &str) -> Result<Element, Error> {
    let mut parser = Parser {
        source,
        position: 0,
    };

    parser.skip_prolog()?;

    parser.element(0)
}

struct Parser<'a> {
    source: &'a str,
    position: usize,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.source[self.position..]
    }

    fn skip_whitespace(&mut self) {
        let rest = self.rest();
        self.position += rest.len() - rest.trim_start().len();
    }

    /// Moves past the first occurrence of `marker`.
    fn skip_past(&mut self, marker: &str) -> Result<(), Error> {
        let offset = self.rest().find(marker).ok_or("unterminated markup")?;
        self.position += offset + marker.len();

        Ok(())
    }

    fn skip_prolog(&mut self) -> Result<(), Error> {
        loop {
            self.skip_whitespace();

            if self.rest().starts_with("<?") {
                self.skip_past("?>")?;
            } else if self.rest().starts_with("<!--") {
                self.skip_past("-->")?;
            } else if self.rest().starts_with("<!") {
                self.skip_doctype()?;
            } else {
                return Ok(());
            }
        }
    }

    /// Skips a DOCTYPE including an optional bracketed internal subset.
    fn skip_doctype(&mut self) -> Result<(), Error> {
        let close = self.rest().find('>').ok_or("unterminated markup")?;

        if let Some(bracket) = self.rest()[..close].find('[') {
            self.position += bracket;
            self.skip_past("]")?;
        }

        self.skip_past(">")
    }

    fn name(&mut self) -> Result<String, Error> {
        let rest = self.rest();
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
            .unwrap_or(rest.len());

        if end == 0 {
            return Err("expected a name");
        }

        let name = rest[..end].to_owned();
        self.position += end;

        Ok(name)
    }

    fn element(&mut self, depth: usize) -> Result<Element, Error> {
        if depth > MAX_DEPTH {
            return Err("elements nested too deeply");
        }

        if !self.rest().starts_with('<') {
            return Err("expected an element");
        }

        self.position += 1;
        let name = self.name()?;
        let attributes = self.attributes()?;
        let mut element = Element {
            name,
            attributes,
            children: Vec::new(),
        };

        if self.rest().starts_with("/>") {
            self.position += 2;

            return Ok(element);
        }

        self.position += 1;
        self.children(&mut element, depth)?;

        Ok(element)
    }

    fn attributes(&mut self) -> Result<Vec<(String, String)>, Error> {
        let mut attributes = Vec::new();

        loop {
            self.skip_whitespace();

            if self.rest().starts_with("/>") || self.rest().starts_with('>') {
                return Ok(attributes);
            }

            let key = self.name()?;
            self.skip_whitespace();

            if !self.rest().starts_with('=') {
                return Err("attribute without a value");
            }

            self.position += 1;
            self.skip_whitespace();
            let quote = self.rest().chars().next().ok_or("unterminated tag")?;

            if quote != '"' && quote != '\'' {
                return Err("unquoted attribute value");
            }

            self.position += 1;
            let end = self.rest().find(quote).ok_or("unterminated attribute")?;
            attributes.push((key, decode_entities(&self.rest()[..end])));
            self.position += end + 1;
        }
    }

    fn children(&mut self, element: &mut Element, depth: usize) -> Result<(), Error> {
        loop {
            let rest = self.rest();

            if rest.is_empty() {
                return Err("unclosed element");
            }

            if rest.starts_with("</") {
                self.skip_past(">")?;

                return Ok(());
            }

            if rest.starts_with("<!--") {
                self.skip_past("-->")?;
            } else if let Some(data) = rest.strip_prefix("<![CDATA[") {
                let end = data.find("]]>").ok_or("unterminated CDATA")?;
                element.children.push(Node::Text(data[..end].to_owned()));
                self.position += "<![CDATA[".len() + end + 3;
            } else if rest.starts_with("<?") {
                self.skip_past("?>")?;
            } else if rest.starts_with('<') {
                let child = self.element(depth + 1)?;
                element.children.push(Node::Element(child));
            } else {
                let end = rest.find('<').unwrap_or(rest.len());
                element
                    .children
                    .push(Node::Text(decode_entities(&rest[..end])));
                self.position += end;
            }
        }
    }
}

/// Longest entity this decoder accepts (`&#x10ffff;` / `&#1114111;` + `;`).
const MAX_ENTITY_SCAN: usize = 16;

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }

    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start..];

        let scan_end = rest.floor_char_boundary(rest.len().min(MAX_ENTITY_SCAN));
        match rest[..scan_end]
            .find(';')
            .and_then(|end| entity(&rest[1..end]).map(|c| (c, end)))
        {
            Some((character, end)) => {
                decoded.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }

    decoded.push_str(rest);

    decoded
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let digits = name.strip_prefix('#')?;

            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };

            char::from_u32(code)
        }
    }
}
