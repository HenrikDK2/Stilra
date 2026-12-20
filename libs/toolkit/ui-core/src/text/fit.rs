use stilra_font::text_units;
use stilra_scale::Scale;

use super::{Label, Style, cache::Lru, shaper::Shaper};

const MAX_LINE_CHARS: usize = 96;
const ELLIPSIS: &str = "…";

/// Byte length of the longest prefix within `limit` buffer pixels, cached.
pub(super) fn line_end(
    shaper: &mut Shaper,
    ends: &mut Lru<(Style, i32), usize>,
    text: &str,
    style: Style,
    limit: i32,
) -> usize {
    // Wrapping must make progress even when the first unit is too wide.
    match fitting_end(shaper, Some(ends), text, style, limit) {
        0 => text_units(text).next().map_or(0, |(_, first)| first.len()),
        end => end,
    }
}

fn measure_fitting_end(shaper: &mut Shaper, text: &str, style: Style, limit: i32) -> usize {
    let mut boundaries = [0; MAX_LINE_CHARS + 1];
    let mut count = 0;

    for (start, unit) in text_units(text).take(MAX_LINE_CHARS) {
        count += 1;
        boundaries[count] = start + unit.len();
    }

    // A label is its rounded-up advance plus a one pixel margin per side.
    let first_wide = shaper
        .with_layout(text, style, |layout| {
            boundaries[1..=count]
                .partition_point(|&end| layout.measure(&text[..end]).ceil() as i32 + 2 <= limit)
        })
        .unwrap_or(count);

    boundaries[first_wide]
}

fn fitting_end(
    shaper: &mut Shaper,
    ends: Option<&mut Lru<(Style, i32), usize>>,
    text: &str,
    style: Style,
    limit: i32,
) -> usize {
    match ends {
        Some(ends) => *ends.get_or_insert_with((style, limit), text, || {
            measure_fitting_end(shaper, text, style, limit)
        }),
        None => measure_fitting_end(shaper, text, style, limit),
    }
}

/// Fit an end ellipsis to whole logical pixels.
pub(super) fn fit_label(
    shaper: &mut Shaper,
    mut ends: Option<&mut Lru<(Style, i32), usize>>,
    text: &str,
    style: Style,
    (limit, scale): (i32, Scale),
) -> Option<Label> {
    let end = fitting_end(shaper, ends.as_deref_mut(), text, style, limit);

    if end == text.len() {
        return shaper.shape(text, style);
    }

    let ellipsis = shaper.shape(ELLIPSIS, style)?.width();
    let ellipsis = scale.physical(scale.logical_ceil(ellipsis));
    let end = fitting_end(shaper, ends, &text[..end], style, limit - ellipsis);
    let cut = format!("{}{ELLIPSIS}", &text[..end]);

    shaper.shape(&cut, style)
}

type Boundaries = [usize; MAX_LINE_CHARS + 1];

/// The suffix needs the last complete units. Keep a rolling window of starts.
fn middle_bounds(text: &str) -> (Boundaries, Boundaries, usize) {
    let mut prefix = [0; MAX_LINE_CHARS + 1];
    let mut starts = [0; MAX_LINE_CHARS];
    let mut n = 0;
    for (start, unit) in text_units(text) {
        if n < MAX_LINE_CHARS {
            prefix[n + 1] = start + unit.len();
        }
        starts[n % MAX_LINE_CHARS] = start;
        n += 1;
    }
    let mut suffix = [text.len(); MAX_LINE_CHARS + 1];
    for (i, offset) in suffix[1..].iter_mut().take(n).enumerate() {
        *offset = starts[(n - i - 1) % MAX_LINE_CHARS];
    }
    (prefix, suffix, n.min(MAX_LINE_CHARS + 1))
}

/// Fit a middle ellipsis, favoring the suffix where the file or folder name sits.
pub(super) fn fit_middle(
    shaper: &mut Shaper,
    text: &str,
    style: Style,
    limit: i32,
) -> Option<Label> {
    let mut cut = String::new();
    let fits = shaper.with_layout(text, style, |layout| {
        let fits = |value: &str| layout.measure(value).ceil() as i32 + 2 <= limit;
        let (prefixes, suffixes, count) = middle_bounds(text);

        if count <= MAX_LINE_CHARS && fits(text) {
            return true;
        }

        let mut candidate = String::new();
        let mut low = 0;
        let mut high = count;
        cut.push_str(ELLIPSIS);

        while low < high {
            let kept = usize::midpoint(low, high);
            let prefix = kept.div_ceil(3);
            let suffix = kept - prefix;
            candidate.clear();
            candidate.push_str(&text[..prefixes[prefix]]);
            candidate.push_str(ELLIPSIS);
            candidate.push_str(&text[suffixes[suffix]..]);

            if fits(&candidate) {
                cut.clear();
                cut.push_str(&candidate);
                low = kept + 1;
            } else {
                high = kept;
            }
        }

        false
    })?;

    shaper.shape(if fits { text } else { &cut }, style)
}

#[test]
fn middle_cuts_preserve_joined_emoji_at_both_ends() {
    let text = format!("👩🏾‍💻{}🇩🇰", "x".repeat(160));
    let (prefix, suffix, count) = middle_bounds(&text);
    assert_eq!(count, MAX_LINE_CHARS + 1);
    assert_eq!(&text[..prefix[1]], "👩🏾‍💻");
    assert_eq!(&text[suffix[1]..], "🇩🇰");
}
