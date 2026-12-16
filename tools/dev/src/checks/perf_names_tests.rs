//! Differential tests of the hand-written matchers in `perf_names` against the regexes they replace.

use super::perf_names::*;
use crate::checks::perf_scan::re;

fn rx(pattern: &regex_lite::Regex, line: &str) -> Vec<(usize, String)> {
    pattern
        .captures_iter(line)
        .map(|c| (c.get(0).map_or(0, |m| m.start()), c[1].to_string()))
        .collect()
}

fn own(found: Vec<(usize, &str)>) -> Vec<(usize, String)> {
    found.into_iter().map(|(a, b)| (a, b.to_string())).collect()
}

#[test]
fn matchers_agree_with_the_regexes() {
    let lines = [
        "a = b = c",
        "a =b=c",
        "x += 1; y <<= 2; z >>= 3; w |= v",
        "if a == b && c != d { e <= f }",
        "let a: u32 = 5;",
        "a + = b",
        "x => y = 1",
        "v.push(1).push(2)",
        "a.b.c.insert(k, v); self.items.retain(|x| x)",
        "a..push(1) 9x.take(1) .set(1)",
        "foo(&mut a.b, &mut  c, &mutd, &mut )",
        "&mut x&mut y",
        "a.push_str(\"é\"); é = 1; b =é",
        "x=",
        "x =",
        "a.remove.push(1)",
        "s.pop()x.next()",
        "let  = 1; let x: u8; y = 2; let (a, b) = t; let z : T",
        "xlet a = 1; let  b :: c = 2; let é = 3; let a;",
        "a.contains(x) || b.c.iter() .find(|x| x) .iter().any(f) 9z.contains(",
        "x..contains(1) v.iter()\t.position(p) w.iter().map(f) .contains(1)",
    ];
    let mut all: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let mut stack = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() && !path.ends_with(".target") {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                all.extend(text.lines().map(str::to_string));
            }
        }
    }
    for line in all.iter().map(String::as_str) {
        let pairs = [
            (
                rx(
                    re!(r"([A-Za-z_][\w.]*)\s*(?:[-+*/%|&^]|<<|>>)?=[^=>]"),
                    line,
                ),
                own(assigned(line)),
            ),
            (
                rx(re!(r"&mut\s+([A-Za-z_][\w.]*)"), line),
                own(borrowed(line)),
            ),
            (
                rx(
                    re!(
                        r"([A-Za-z_][\w.]*)\.(?:push|push_str|clear|insert|pop|remove|truncate|extend|next|take|set|swap|retain)\("
                    ),
                    line,
                ),
                own(mutated(line)),
            ),
        ];
        let lets_rx: Vec<(usize, String)> = re!(r"\blet\s+([^=;]+?)\s*(?::[^=]*)?=")
            .captures_iter(line)
            .map(|c| (c.get(0).map_or(0, |m| m.start()), c[1].to_string()))
            .collect();
        assert_eq!(lets_rx, own(bindings(line)), "{line}");
        let calls_rx: Vec<(usize, String, bool, usize)> =
            re!(r"([A-Za-z_][\w.]*)\.(contains\(|iter\(\)\s*\.(?:find|position|any)\()")
                .captures_iter(line)
                .map(|c| {
                    let tail = c.get(2).map_or(0, |m| m.end());
                    (
                        c.get(0).map_or(0, |m| m.start()),
                        c[1].to_string(),
                        c[2].starts_with("contains"),
                        tail,
                    )
                })
                .collect();
        let calls_own: Vec<(usize, String, bool, usize)> = calls(line)
            .into_iter()
            .map(|c| (c.col, c.receiver.to_string(), c.contains, c.tail))
            .collect();
        assert_eq!(calls_rx, calls_own, "{line}");
        for (regex, manual) in pairs {
            assert_eq!(regex, manual, "{line}");
        }
    }
}
