//! Declared container kinds per name for the perf check: a name is a `Vec` only when every
//! declaration of it in the file says so.

use super::perf_scan::re;
use std::collections::BTreeMap;

const PRIMITIVES: [&str; 17] = [
    "String",
    "&str",
    "PathBuf",
    "char",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "&'static str",
];

#[derive(Default)]
struct Decl {
    vec: bool,
    other: bool,
    elems: Vec<String>,
}

#[derive(Default)]
struct Table(BTreeMap<String, Decl>);

/// Declarations of a file, collected on first use: most files never need them.
pub struct Decls<'a> {
    code: &'a [String],
    table: std::cell::OnceCell<Table>,
}

/// Text between the first opening bracket of `text` (after `Vec` or `&[`) and its match.
fn element(text: &str) -> Option<String> {
    let start = text.find(['<', '['])? + 1;
    let (mut depth, mut end) = (1, None);
    for (i, c) in text[start..].char_indices() {
        match c {
            '<' | '[' | '(' => depth += 1,
            '>' | ']' | ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            end = Some(start + i);
            break;
        }
    }
    end.map(|end| text[start..end].trim().to_string())
}

/// Element of a `Vec<T>` (or, with `types`, `&[T]`) at the start of `ty`; "_" when unstated.
/// Fixed arrays and array literals are bounded and never count.
fn vec_type(ty: &str, types: bool) -> Option<String> {
    let ty = ty.trim_start();
    let ty = ty.strip_prefix('&').unwrap_or(ty).trim_start();
    let ty = ty.strip_prefix("mut ").unwrap_or(ty).trim_start();
    if ty.starts_with("Vec<") {
        element(ty).or_else(|| Some("_".into()))
    } else if types && ty.starts_with('[') {
        element(ty).filter(|e| !e.contains(';'))
    } else if ty.starts_with("Vec::") || ty.starts_with("vec!") {
        Some("_".into())
    } else {
        None
    }
}

impl Table {
    fn note(&mut self, name: &str, elem: Option<String>) {
        let decl = self.0.entry(name.to_string()).or_default();
        match elem {
            Some(elem) => {
                (decl.vec, decl.elems) = (true, [decl.elems.clone(), vec![elem]].concat())
            }
            None => decl.other = true,
        }
    }

    pub fn is_vec(&self, name: &str) -> bool {
        self.0.get(name).is_some_and(|d| d.vec && !d.other)
    }

    /// Not declared as anything but a `Vec` (undeclared names qualify).
    pub fn maybe_vec(&self, name: &str) -> bool {
        self.0.get(name).is_none_or(|d| d.vec && !d.other)
    }

    fn elems_all(&self, name: &str, accept: impl Fn(&str) -> bool) -> bool {
        self.is_vec(name) && self.0[name].elems.iter().all(|e| accept(e))
    }

    /// Every declaration of `name` is a `Vec` of ordered primitives.
    pub fn primitive(&self, name: &str) -> bool {
        self.elems_all(name, |e| PRIMITIVES.contains(&e))
    }

    pub fn float(&self, name: &str) -> bool {
        self.elems_all(name, |e| e == "f64" || e == "f32")
    }
}

impl<'a> Decls<'a> {
    pub fn new(code: &'a [String]) -> Self {
        Self {
            code,
            table: std::cell::OnceCell::new(),
        }
    }

    fn table(&self) -> &Table {
        self.table.get_or_init(|| collect(self.code))
    }

    pub fn is_vec(&self, name: &str) -> bool {
        self.table().is_vec(name)
    }

    pub fn maybe_vec(&self, name: &str) -> bool {
        self.table().maybe_vec(name)
    }

    pub fn primitive(&self, name: &str) -> bool {
        self.table().primitive(name)
    }

    pub fn float(&self, name: &str) -> bool {
        self.table().float(name)
    }
}

/// Whether the line has a `:` that does not precede another `:`: a necessary condition of a typed name.
fn single_colon(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes
        .iter()
        .enumerate()
        .any(|(i, &b)| b == b':' && bytes.get(i + 1) != Some(&b':'))
}

fn collect(code: &[String]) -> Table {
    let mut decls = Table::default();
    for line in code
        .iter()
        .filter(|l| l.contains(':') || l.contains("let "))
    {
        if let Some(found) = line
            .contains("let")
            .then(|| re!(r"\blet\s+(?:mut\s+)?([a-z_]\w*)\s*(:[^=]*)?(?:=(.*))?").captures(line))
            .flatten()
        {
            let annotated = found.get(2).map(|m| m.as_str()[1..].to_string());
            let init = found.get(3).map_or("", |m| m.as_str());
            let turbofish = init
                .find("collect::<")
                .and_then(|at| vec_type(&init[at + 10..], false));
            let elem = match annotated {
                Some(ty) => vec_type(&ty, true),
                None => vec_type(init, false).or(turbofish),
            };
            decls.note(&found[1], elem);
            continue;
        }
        if !single_colon(line) {
            continue;
        }
        for found in re!(r"\b([a-z_]\w*)\s*:(?:[^:]|$)").captures_iter(line) {
            let rest = &line[found.get(0).map_or(0, |m| m.end() - 1)..];
            decls.note(&found[1], vec_type(rest, true));
        }
    }
    decls
}
