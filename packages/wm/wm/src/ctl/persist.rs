//! `--persist`: write `hdr = yes|no` into the `output NAME { }` block of the config text.

pub(super) fn set_hdr(text: &str, output: &str, on: bool) -> String {
    let value = if on { "yes" } else { "no" };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();

    let Some(open) = lines.iter().position(|line| opens_block(line, output)) else {
        let mut out = text.to_owned();

        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }

        out.push_str(&format!("output {output} {{\n    hdr = {value}\n}}\n"));
        return out;
    };

    let close = lines[open..]
        .iter()
        .position(|line| line.trim() == "}")
        .map_or(lines.len(), |at| open + at);

    if let Some(at) = (open + 1..close).find(|&at| key(&lines[at]) == Some("hdr")) {
        let indent: String = lines[at]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        lines[at] = format!("{indent}hdr = {value}");
    } else {
        lines.insert(open + 1, format!("    hdr = {value}"));
    }

    let mut out = lines.join("\n");
    out.push('\n');

    out
}

fn key(line: &str) -> Option<&str> {
    line.split('=')
        .next()
        .map(str::trim)
        .filter(|key| !key.starts_with('#'))
}

fn opens_block(line: &str, output: &str) -> bool {
    let mut words = line.split_whitespace();
    words.next() == Some("output")
        && words.next().map(|name| name.trim_matches('"')) == Some(output)
        && line.trim_end().ends_with('{')
}
