use crate::{IconKind, Rect, text::Label};

pub(super) enum Content {
    Text(Box<Label>, Rect),
    Icon(IconKind, i32),
}

impl Content {
    pub(super) fn text(label: Label) -> Self {
        let ink = label.ink_bounds();
        Self::Text(Box::new(label), ink)
    }

    pub(super) fn width(&self) -> i32 {
        match self {
            Self::Text(_, ink) => ink.width.max(0),
            Self::Icon(_, size) => *size,
        }
    }
}

pub(super) fn fit_items<T: Copy>(
    mut items: Vec<(Option<T>, Content)>,
    ellipsis: Option<Content>,
    (available, minimum): (i32, i32),
    space: impl Fn(&Content) -> i32,
    mut fit: impl FnMut(T, i32) -> Option<Content>,
) -> Vec<(Option<T>, Content)> {
    if items.iter().map(|(_, body)| space(body)).sum::<i32>() <= available {
        return items;
    }

    let root = if items.len() > 1 { items.pop() } else { None };
    let marker = ellipsis.filter(|_| items.len() > 1);
    let reserve =
        root.as_ref().map_or(0, |(_, body)| space(body)) + marker.as_ref().map_or(0, &space);
    let keep_root = available - reserve >= minimum;

    let limit = if keep_root {
        available - reserve
    } else {
        available
    };

    if let Some((Some(current), body)) = items.first_mut()
        && space(body) > limit
    {
        let Some(fitted) = fit(*current, limit) else {
            return Vec::new();
        };

        *body = fitted;
    }

    let mut used = 0;
    let keep = items
        .iter()
        .take_while(|(_, body)| {
            used += space(body);
            used <= limit
        })
        .count();
    let omitted = keep < items.len();
    items.truncate(keep);

    if keep_root {
        if omitted && let Some(body) = marker {
            items.push((None, body));
        }

        items.extend(root);
    }

    items
}
