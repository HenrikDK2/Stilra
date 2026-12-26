//! The CSS subset used inside SVG: simple selectors in `<style>` and `style` attributes.

use crate::xml::Element;

/// One selector part of a rule; descendant and attribute selectors are not supported.
struct Selector {
    tag: Option<String>,
    class: Option<String>,
}

impl Selector {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();

        if text.is_empty() || text.contains([' ', '>', '+', '~', '[', ':', '#']) {
            return None;
        }

        let (tag, class) = match text.split_once('.') {
            Some((tag, class)) => (tag, Some(class)),
            None => (text, None),
        };

        Some(Self {
            tag: Some(tag)
                .filter(|tag| !tag.is_empty() && *tag != "*")
                .map(str::to_owned),
            class: class.map(str::to_owned),
        })
    }

    fn matches(&self, element: &Element) -> bool {
        let class_matches = self.class.as_ref().is_none_or(|class| {
            element
                .attribute("class")
                .is_some_and(|classes| classes.split_whitespace().any(|name| name == class))
        });

        class_matches && self.tag.as_ref().is_none_or(|tag| *tag == element.name)
    }
}

struct Rule {
    selectors: Vec<Selector>,
    declarations: Vec<Declaration>,
}

#[derive(Default)]
pub struct Stylesheet {
    rules: Vec<Rule>,
}

impl Stylesheet {
    /// Adds the rules of one `<style>` element's text.
    pub fn add(&mut self, text: &str) {
        let text = strip_comments(text);
        let mut rest = text.as_str();

        while let Some(open) = rest.find('{') {
            let Some(close) = rest[open..].find('}').map(|offset| open + offset) else {
                return;
            };

            let selectors: Vec<Selector> = rest[..open]
                .split(',')
                .filter_map(Selector::parse)
                .collect();

            if !selectors.is_empty() {
                self.rules.push(Rule {
                    selectors,
                    declarations: declarations(&rest[open + 1..close]),
                });
            }

            rest = &rest[close + 1..];
        }
    }

    /// Matching declarations in cascade order, weakest first. Importance
    /// precedes specificity, inline styles outrank selectors at equal
    /// importance, and source order breaks ties.
    pub fn matching(&self, element: &Element) -> impl Iterator<Item = (String, String)> {
        let mut matches = Vec::new();
        for rule in &self.rules {
            let specificity = rule
                .selectors
                .iter()
                .filter(|s| s.matches(element))
                .map(|s| 2 * u8::from(s.class.is_some()) + u8::from(s.tag.is_some()))
                .max();
            if let Some(rank) = specificity {
                matches.extend(rule.declarations.iter().cloned().map(|d| (rank, d)));
            }
        }

        if let Some(inline) = element.attribute("style") {
            matches.extend(declarations(inline).into_iter().map(|d| (4, d)));
        }

        matches.sort_by_key(|(rank, d)| (d.important, *rank));
        matches.into_iter().map(|(_, d)| (d.name, d.value))
    }
}

#[derive(Clone)]
struct Declaration {
    name: String,
    value: String,
    important: bool,
}

fn strip_comments(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(start) = rest.find("/*") {
        stripped.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        rest = after.find("*/").map_or("", |end| &after[end + 2..]);
    }

    stripped.push_str(rest);

    stripped
}

/// Splits `name: value; name: value` into trimmed pairs.
fn declarations(text: &str) -> Vec<Declaration> {
    text.split(';')
        .filter_map(|declaration| declaration.split_once(':'))
        .map(|(name, value)| {
            let important = value
                .rsplit_once('!')
                .filter(|(_, end)| end.trim().eq_ignore_ascii_case("important"));
            Declaration {
                name: name.trim().to_owned(),
                value: important.map_or(value, |(v, _)| v).trim().to_owned(),
                important: important.is_some(),
            }
        })
        .filter(|d| !d.name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::strip_comments;

    #[test]
    fn strip_comments_handles_slash_star_slash() {
        assert_eq!(strip_comments("a/*/hidden*/b"), "ab");
        assert_eq!(strip_comments("a/*/unclosed"), "a");
        assert_eq!(strip_comments("a/**/b"), "ab");
    }
}
