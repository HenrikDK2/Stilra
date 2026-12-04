fn suffix(index: usize) -> &'static str {
    match (index % 100, index % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}

pub(super) fn column_index(name: &str, count: usize) -> Option<usize> {
    match (name, count) {
        ("left", 2 | 3) => Some(0),
        ("right", 2 | 3) => Some(count - 1),
        ("middle", 3) => Some(1),
        _ => {
            let end = name
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(name.len());
            let (number, ending) = name.split_at(end);
            let index = number.parse::<usize>().ok()?;
            (index > 0
                && index <= count
                && !number.starts_with('0')
                && (ending.is_empty() || ending == suffix(index)))
            .then(|| index - 1)
        }
    }
}

pub(super) fn column_names(count: usize) -> Vec<String> {
    let mut names = Vec::new();
    if (2..=3).contains(&count) {
        names.extend(["left".into(), "right".into()]);
    }
    if count == 3 {
        names.push("middle".into())
    }
    for index in 1..=count {
        names.extend([index.to_string(), format!("{index}{}", suffix(index))]);
    }
    names
}
