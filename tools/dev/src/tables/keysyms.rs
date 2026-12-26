//! Keysym table: names and values from `xkbcommon-keysyms.h`, Unicode from libxkbcommon's own
//! `keysym-utf.c` table and the rules around it (`xkb_keysym_to_utf32`), so no library call.
//! Rows whose Unicode value the rule in `keysym.rs` derives, or that have none, omit it.

use regex_lite::Regex;
use std::collections::HashMap;
use std::fs;
use stilra_tool_common::Result;

pub fn generate(header: &str, utf_source: &str) -> Result<String> {
    let header_text = fs::read_to_string(header).map_err(|e| format!("{header}: {e}"))?;
    let source = fs::read_to_string(utf_source).map_err(|e| format!("{utf_source}: {e}"))?;
    let table = parse_table(&source)?;
    let defines =
        Regex::new(r"^XKB_KEY_(\w+)\s+(0x[0-9a-fA-F]+)(?:\s|$)").map_err(|e| e.to_string())?;
    let mut rows: Vec<(String, u32)> = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for (index, line) in header_text.lines().enumerate() {
        let Some(row) = line.trim_start().strip_prefix("#define") else {
            continue;
        };

        let row = row.trim_start();
        if !row.starts_with("XKB_KEY_") {
            continue;
        }

        let capture = defines
            .captures(row)
            .ok_or_else(|| format!("{header}:{}: invalid keysym definition", index + 1))?;
        let name = capture[1].to_owned();
        if !names.insert(name.clone()) {
            return Err(format!("{header}:{}: duplicate keysym {name}", index + 1));
        }

        rows.push((name, hex(&capture[2])?));
    }

    let rules = Rules::new(&rows, table)?;
    let mut lines: Vec<(String, String)> = rows
        .iter()
        .map(|(name, value)| {
            let unicode = rules.to_utf32(*value);

            let line = if unicode == 0 || Some(unicode) == derived(*value) {
                format!("{name} {value:x}")
            } else {
                format!("{name} {value:x} {unicode:x}")
            };

            (name.clone(), line)
        })
        .collect();
    lines.sort_by(|a, b| a.0.cmp(&b.0));
    let mut text = lines
        .into_iter()
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n");
    text.push('\n');

    Ok(text)
}

fn hex(text: &str) -> Result<u32> {
    u32::from_str_radix(&text[2..], 16).map_err(|e| format!("{text}: {e}"))
}

/// `{ 0x01a1, false, 0x0104 }` rows of `keysymtab[]`.
fn parse_table(source: &str) -> Result<HashMap<u32, u32>> {
    let start = source
        .find("keysymtab[] = {")
        .ok_or("keysym-utf.c has no keysymtab")?;
    let rows = &source[start + "keysymtab[] = {".len()..];
    let (rows, _) = rows
        .split_once("\n};")
        .ok_or("keysymtab has no closing brace")?;
    let definition =
        Regex::new(r"^\{\s*(0x[0-9a-fA-F]+),\s*(?:true|false),\s*(0x[0-9a-fA-F]+)\s*\},?")
            .map_err(|e| e.to_string())?;
    let mut table = HashMap::new();

    for line in rows.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line.starts_with("/*") || line.starts_with("//") {
            continue;
        }

        let row = definition
            .captures(line)
            .ok_or_else(|| format!("invalid keysymtab row {line:?}"))?;
        if table.insert(hex(&row[1])?, hex(&row[2])?).is_some() {
            return Err(format!("duplicate keysymtab entry {}", &row[1]));
        }
    }

    if table.len() < 500 {
        return Err(format!("keysymtab parsed to {} rows", table.len()));
    }

    Ok(table)
}

/// Mirror of the rule in `src/keysym.rs`: what needs no table row.
fn derived(value: u32) -> Option<u32> {
    if (0x20..=0x7E).contains(&value) || (0xA0..=0xFF).contains(&value) {
        Some(value)
    } else if (0x0100_0000..=0x0110_FFFF).contains(&value) {
        Some(value - 0x0100_0000)
    } else {
        None
    }
}

/// `xkb_keysym_to_utf32` (libxkbcommon 1.13) with the header constants it names.
struct Rules {
    table: HashMap<u32, u32>,
    names: HashMap<String, u32>,
}

impl Rules {
    fn new(rows: &[(String, u32)], table: HashMap<u32, u32>) -> Result<Self> {
        let names: HashMap<String, u32> = rows.iter().cloned().collect();

        for needed in NEEDED {
            if !names.contains_key(*needed) {
                return Err(format!("header lacks XKB_KEY_{needed}"));
            }
        }

        Ok(Self { table, names })
    }

    fn at(&self, name: &str) -> u32 {
        self.names[name]
    }

    /// 0 means no conversion.
    fn to_utf32(&self, keysym: u32) -> u32 {
        if derived(keysym).is_some_and(|_| keysym < 0x0100_0000) {
            return keysym;
        }

        if keysym == self.at("KP_Space") {
            return 0x20;
        }

        let single = [
            "Return", "Escape", "Delete", "KP_Tab", "KP_Enter", "KP_Equal",
        ];
        let special = (self.at("BackSpace")..=self.at("Clear")).contains(&keysym)
            || (self.at("KP_Multiply")..=self.at("KP_9")).contains(&keysym)
            || single.iter().any(|name| self.at(name) == keysym);

        if special {
            return keysym & 0x7F;
        }

        if (0x0100_D800..=0x0100_DFFF).contains(&keysym) {
            return 0;
        }

        if (0x0100_0000..=0x0110_FFFF).contains(&keysym) {
            return keysym - 0x0100_0000;
        }

        if (self.at("XF86Numeric0")..=self.at("XF86Numeric9")).contains(&keysym) {
            return keysym - self.at("XF86Numeric0") + 0x30;
        }

        if keysym == self.at("XF86NumericStar") {
            return 0x2A;
        }

        if keysym == self.at("XF86NumericPound") {
            return 0x23;
        }

        self.table.get(&keysym).copied().unwrap_or(0)
    }
}

const NEEDED: &[&str] = &[
    "KP_Space",
    "BackSpace",
    "Clear",
    "KP_Multiply",
    "KP_9",
    "Return",
    "Escape",
    "Delete",
    "KP_Tab",
    "KP_Enter",
    "KP_Equal",
    "XF86Numeric0",
    "XF86Numeric9",
    "XF86NumericStar",
    "XF86NumericPound",
];
