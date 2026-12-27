//! Styled runs inside a plain string: the one place markup ranges are cut into pieces.

use std::ops::Range;

/// A bold and/or underlined byte range of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub bold: bool,
    pub underline: bool,
}

/// A slice of the text with one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    pub text: &'a str,
    pub bold: bool,
    pub underline: bool,
}

/// Whether any span is bold; such a body is wrapped at the bold weight.
pub fn any_bold(spans: &[Span]) -> bool {
    spans.iter().any(|span| span.bold)
}

/// Cut `text[range]` at the span edges into styled pieces, in order. Gaps are plain pieces;
/// empty pieces are dropped.
///
/// ```
/// use stilra_ui_core_paint::text::spans::{Span, pieces};
///
/// let spans = [Span { range: 2..4, bold: true, underline: false }];
/// let cut = pieces("abcdef", &spans, 0..6);
/// assert_eq!(cut.iter().map(|piece| piece.text).collect::<Vec<_>>(), ["ab", "cd", "ef"]);
/// assert!(cut[1].bold && !cut[0].bold);
/// ```
pub fn pieces<'a>(text: &'a str, spans: &[Span], range: Range<usize>) -> Vec<Piece<'a>> {
    let mut result = Vec::new();
    let mut at = range.start;
    let mut push = |from: usize, to: usize, bold, underline| {
        if from < to {
            result.push(Piece {
                text: &text[from..to],
                bold,
                underline,
            });
        }
    };

    for span in spans
        .iter()
        .filter(|span| span.range.end > range.start && span.range.start < range.end)
    {
        let from = span.range.start.max(at);
        let to = span.range.end.min(range.end);
        push(at, from, false, false);
        push(from, to, span.bold, span.underline);
        at = at.max(to);
    }

    push(at, range.end, false, false);

    result
}
