//! Layout blocks: column widths, fill order, overflow column, and empty-column handling.

use super::columns::{column_index, column_names};
use super::*;

/// Column names valid in two- or three-column layouts.
const SIDE_COLUMNS: [&str; 3] = ["left", "middle", "right"];

const COLUMN_EXPECTED: &str = "left, middle, right, or a column number such as 1 or 1st";

impl Block<'_> {
    pub(super) fn finish_layout(self, config: &mut Config, errors: &mut Vec<Diagnostic>) {
        let Some(&weights) = self.fields.get("columns") else {
            self.check_columns_without_widths(errors);
            return;
        };

        let widths = column_widths(weights, errors);
        let count = weights.text.split_whitespace().count();

        let order: Vec<usize> = match self.fields.get("fill") {
            Some(fill) => fill
                .text
                .split(',')
                .filter_map(|item| resolve_column(fill.part(item.trim()), count, errors))
                .collect(),
            None => (0..count).collect(),
        };

        let extra = self
            .fields
            .get("extra")
            .and_then(|&extra| resolve_column(extra, count, errors))
            .or(order.last().copied());
        let keep_empty = self
            .fields
            .get("empty")
            .is_some_and(|&empty| keeps_empty_columns(empty, errors));

        if let Some(extra) = extra
            && widths.len() == count
            && !order.is_empty()
        {
            let mut layout = Layout::new(self.label.text.into(), widths, order, extra, keep_empty);
            layout.gaps = self.gaps;
            config.layouts.push(layout);
        }
    }

    /// Reports the missing widths, then checks `fill` and `extra` names as far as
    /// possible without knowing the column count.
    fn check_columns_without_widths(&self, errors: &mut Vec<Diagnostic>) {
        if !self.suggested_columns {
            errors.push(self.label.problem(MISSING_COLUMNS));
        }

        for name in ["fill", "extra"] {
            let Some(value) = self.fields.get(name) else {
                continue;
            };

            for item in value.text.split(',') {
                let word = value.part(item.trim());
                let valid = SIDE_COLUMNS.contains(&word.text)
                    || column_index(word.text, usize::MAX).is_some();
                if !valid {
                    let mut diagnostic = word.unknown(COLUMN, &SIDE_COLUMNS);
                    diagnostic.expected = COLUMN_EXPECTED.into();
                    errors.push(diagnostic);
                }
            }
        }
    }
}

/// Parses positive column weights; an optional `%` suffix is ignored.
fn column_widths(weights: Word, errors: &mut Vec<Diagnostic>) -> Vec<f64> {
    let mut widths = Vec::new();

    for weight in weights.text.split_whitespace() {
        match weight.strip_suffix('%').unwrap_or(weight).parse::<f64>() {
            Ok(width) if width > 0.0 && width.is_finite() => widths.push(width),
            _ => errors.push(weights.part(weight).width_error()),
        }
    }

    widths
}

/// Converts a column name to its index in a layout with `count` columns.
fn resolve_column(word: Word, count: usize, errors: &mut Vec<Diagnostic>) -> Option<usize> {
    let found = column_index(word.text, count);

    if found.is_none() {
        let names = column_names(count);
        let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut diagnostic = word.unknown(COLUMN, &name_refs);

        if word.text == "middle" {
            diagnostic.message = MIDDLE.into();
        }

        errors.push(diagnostic);
    }

    found
}

fn keeps_empty_columns(value: Word, errors: &mut Vec<Diagnostic>) -> bool {
    match value.text {
        "collapse" => false,
        "keep" => true,
        _ => {
            errors.push(value.unknown(EMPTY, &["keep", "collapse"]));
            false
        }
    }
}
