//! Edit named level-two Markdown sections without changing surrounding content.

use crate::Result;

fn section_range(lines: &[&str], section: &str) -> Result<(usize, usize)> {
    let heading = format!("## {section}");
    let start = lines
        .iter()
        .position(|line| *line == heading)
        .ok_or_else(|| format!("no `{heading}` section"))?
        + 1;
    let end = (start..lines.len())
        .find(|&index| lines[index].starts_with("## "))
        .unwrap_or(lines.len());

    Ok((start, end))
}

/// Append a list item before the section's trailing blank lines.
pub fn append_item(text: &str, section: &str, item: &str) -> Result<String> {
    let mut lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let (start, mut end) = section_range(&lines, section)?;

    while end > start && lines[end - 1].trim().is_empty() {
        end -= 1;
    }

    let entry = format!("- {item}");
    lines.insert(end, &entry);

    Ok(lines.join("\n") + "\n")
}

/// Replace the section body, retaining a blank line before the next section.
pub fn replace_section(text: &str, section: &str, body: &[String]) -> Result<String> {
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    let (start, end) = section_range(&lines, section)?;
    let mut kept: Vec<String> = lines[..start].iter().map(ToString::to_string).collect();
    kept.extend(body.iter().cloned());

    if end < lines.len() {
        kept.push(String::new());
    }

    kept.extend(lines[end..].iter().map(ToString::to_string));

    Ok(kept.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::{append_item, replace_section};

    #[test]
    fn appends_at_the_end_of_the_named_section() {
        let text = "# H\n\n## Workers\n- a\n\n## Next\n- n\n";

        assert_eq!(
            append_item(text, "Workers", "b").unwrap(),
            "# H\n\n## Workers\n- a\n- b\n\n## Next\n- n\n"
        );
        assert!(append_item(text, "Nope", "b").is_err());
        assert_eq!(
            append_item("## Last", "Last", "x").unwrap(),
            "## Last\n- x\n"
        );
    }

    #[test]
    fn replaces_only_the_named_section() {
        let text = "# H\n\n## Workers\n- old\n\n## Next\n- n\n";
        let body = vec!["- new".to_string()];

        assert_eq!(
            replace_section(text, "Workers", &body).unwrap(),
            "# H\n\n## Workers\n- new\n\n## Next\n- n\n"
        );
        assert!(replace_section(text, "Nope", &body).is_err());
        assert_eq!(
            replace_section("## Last\nold", "Last", &[]).unwrap(),
            "## Last\n"
        );
    }
}
