//! Unicode data for the filename fold: full case folding, canonical decomposition and
//! composition (NFD/NFC), general category, read from the UCD text files.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use stilra_tool_common::Result;

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

pub struct Ucd {
    pub version: String,
    fold: HashMap<u32, Vec<u32>>,
    decomposition: HashMap<u32, Vec<u32>>,
    combining: HashMap<u32, u8>,
    mark: HashSet<u32>,
    compose: HashMap<(u32, u32), u32>,
}

fn data_lines(path: &Path) -> Result<Vec<String>> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;

    Ok(text.lines().map(str::to_string).collect())
}

fn scalar(text: &str) -> Result<u32> {
    let code = u32::from_str_radix(text.trim(), 16).map_err(|e| format!("{text}: {e}"))?;
    if code > 0x10ffff {
        return Err(format!("out-of-range Unicode character {text}"));
    }
    Ok(code)
}

fn scalars(text: &str) -> Result<Vec<u32>> {
    text.split_whitespace().map(scalar).collect()
}

fn content(line: &str) -> &str {
    line.split_once('#').map_or(line, |(data, _)| data).trim()
}

impl Ucd {
    pub fn load(dir: &Path) -> Result<Self> {
        let mut ucd = Self {
            version: String::new(),
            fold: HashMap::new(),
            decomposition: HashMap::new(),
            combining: HashMap::new(),
            mark: HashSet::new(),
            compose: HashMap::new(),
        };

        for line in data_lines(&dir.join("CaseFolding.txt"))? {
            if let Some(version) = line.strip_prefix("# CaseFolding-") {
                ucd.version = version.trim_end_matches(".txt").to_string();
            }

            let data = content(&line);
            if data.is_empty() {
                continue;
            }

            let fields: Vec<&str> = data.split(';').map(str::trim).collect();
            let [code, status, mapping, ""] = fields.as_slice() else {
                return Err(format!("invalid CaseFolding.txt row {line:?}"));
            };

            let code = scalar(code)?;
            let mapping = scalars(mapping)?;
            if mapping.is_empty() || !matches!(*status, "C" | "F" | "S" | "T") {
                return Err(format!("invalid CaseFolding.txt row {line:?}"));
            }
            if matches!(*status, "C" | "F") && ucd.fold.insert(code, mapping).is_some() {
                return Err(format!("duplicate full case folding for {code:x}"));
            }
        }

        let mut previous = None;
        for line in data_lines(&dir.join("UnicodeData.txt"))? {
            let fields: Vec<&str> = line.split(';').collect();
            if fields.len() != 15 || fields[2].is_empty() {
                return Err(format!("invalid UnicodeData.txt row {line:?}"));
            }
            let code = scalar(fields[0])?;
            if previous.replace(code).is_some_and(|last| last >= code) {
                return Err(format!("unordered UnicodeData entry {code:x}"));
            }
            if fields[2].starts_with('M') {
                ucd.mark.insert(code);
            }

            let class = fields[3]
                .parse::<u8>()
                .map_err(|_| format!("invalid combining class for {code:x}"))?;
            if class != 0 {
                ucd.combining.insert(code, class);
            }

            if !fields[5].is_empty() && !fields[5].starts_with('<') {
                ucd.decomposition.insert(code, scalars(fields[5])?);
            }
        }

        let mut excluded = HashSet::new();
        for line in data_lines(&dir.join("DerivedNormalizationProps.txt"))? {
            let data = content(&line);
            if data.is_empty() {
                continue;
            }

            let (range, property) = data
                .split_once(';')
                .ok_or_else(|| format!("invalid DerivedNormalizationProps.txt row {line:?}"))?;
            if property.trim() == "Full_Composition_Exclusion" {
                let (first, last) = range.split_once("..").unwrap_or((range, range));
                let (first, last) = (scalar(first)?, scalar(last)?);
                if first > last {
                    return Err(format!("reversed Unicode range {line:?}"));
                }

                excluded.extend(first..=last);
            }
        }

        for (code, parts) in &ucd.decomposition {
            if parts.len() == 2 && !excluded.contains(code) {
                ucd.compose.insert((parts[0], parts[1]), *code);
            }
        }

        if ucd.fold.is_empty() || ucd.compose.is_empty() {
            return Err(format!("{}: incomplete UCD", dir.display()));
        }

        Ok(ucd)
    }

    /// Full case folding (`str.casefold`).
    pub fn casefold(&self, text: &[u32]) -> Vec<u32> {
        text.iter()
            .flat_map(|code| self.fold.get(code).cloned().unwrap_or_else(|| vec![*code]))
            .collect()
    }

    fn decompose_into(&self, code: u32, out: &mut Vec<u32>) {
        if (S_BASE..S_BASE + S_COUNT).contains(&code) {
            let index = code - S_BASE;
            out.push(L_BASE + index / N_COUNT);
            out.push(V_BASE + (index % N_COUNT) / T_COUNT);

            if !index.is_multiple_of(T_COUNT) {
                out.push(T_BASE + index % T_COUNT);
            }
        } else if let Some(parts) = self.decomposition.get(&code) {
            for part in parts {
                self.decompose_into(*part, out);
            }
        } else {
            out.push(code);
        }
    }

    pub fn nfd(&self, text: &[u32]) -> Vec<u32> {
        let mut out = Vec::new();

        for code in text {
            self.decompose_into(*code, &mut out);
        }

        // Canonical ordering: stable sort of each run of non-starters by combining class.
        let class = |code: &u32| self.combining.get(code).copied().unwrap_or(0);
        let mut start = 0;

        while start < out.len() {
            if class(&out[start]) == 0 {
                start += 1;
                continue;
            }

            let end = out[start..]
                .iter()
                .position(|code| class(code) == 0)
                .map_or(out.len(), |at| start + at);
            out[start..end].sort_by_key(class);
            start = end;
        }

        out
    }

    pub fn nfc(&self, text: &[u32]) -> Vec<u32> {
        let decomposed = self.nfd(text);
        let mut out: Vec<u32> = Vec::new();
        let mut starter: Option<usize> = None;
        let mut last_class = 0u8;

        for &code in &decomposed {
            let class = self.combining.get(&code).copied().unwrap_or(0);

            if let Some(at) = starter {
                let adjacent = out.len() - 1 == at;
                let blocked = !adjacent && (last_class == 0 || last_class >= class);

                if !blocked && let Some(joined) = self.pair(out[at], code) {
                    out[at] = joined;
                    continue;
                }
            }

            if class == 0 {
                starter = Some(out.len());
            }

            last_class = class;
            out.push(code);
        }

        out
    }

    fn pair(&self, first: u32, second: u32) -> Option<u32> {
        if (L_BASE..L_BASE + L_COUNT).contains(&first)
            && (V_BASE..V_BASE + V_COUNT).contains(&second)
        {
            return Some(S_BASE + ((first - L_BASE) * V_COUNT + (second - V_BASE)) * T_COUNT);
        }

        if (S_BASE..S_BASE + S_COUNT).contains(&first)
            && (first - S_BASE).is_multiple_of(T_COUNT)
            && (T_BASE + 1..T_BASE + T_COUNT).contains(&second)
        {
            return Some(first + (second - T_BASE));
        }

        self.compose.get(&(first, second)).copied()
    }

    pub fn is_mark(&self, code: u32) -> bool {
        self.mark.contains(&code)
    }
}
