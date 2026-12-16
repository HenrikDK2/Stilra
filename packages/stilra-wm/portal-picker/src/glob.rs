//! Shell-style title globs.

/// Shell-style glob: `*` any run, `?` one character, everything else
/// literal. Empty pattern matches any title.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }

    let mut chars = pattern.chars();
    let mut pattern = Vec::new();

    while let Some(ch) = chars.next() {
        pattern.push(if ch == '\\' {
            (chars.next().unwrap_or(ch), true)
        } else {
            (ch, false)
        });
    }

    let text: Vec<char> = text.chars().collect();

    // Greedy match with backtracking to the last star.
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;

    while t < text.len() {
        match pattern.get(p) {
            Some(('*', false)) => {
                star = Some((p, t));
                p += 1;
            }
            Some(('?', false)) => {
                p += 1;
                t += 1;
            }
            Some((literal, _)) if *literal == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((star_p, star_t)) => {
                    p = star_p + 1;
                    t = star_t + 1;
                    star = Some((star_p, star_t + 1));
                }
                None => return false,
            },
        }
    }

    pattern[p..].iter().all(|c| *c == ('*', false))
}
