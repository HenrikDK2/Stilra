//! Main-loop token constants and lazy-gate bits against the wm sources (`check_tokens` of
//! `scripts/profile/evaluate.py`).

use super::rust_text::const_value;
use super::{read_lossy, root, verdict};
use crate::spanmap::{FAMILIES, TOKENS};
use crate::surface_report::GATE_BITS;

const LAZY: &str = "packages/wm/wm/src/state/lazy.rs";

/// Every mapped token names its file, and its Rust constant evaluates to the token.
#[test]
fn token_constants() {
    let root = root();
    let mut errors = Vec::new();

    for (token, _, path, constant) in TOKENS {
        let file = root.join(path);

        if !file.exists() {
            errors.push(format!("span map: token {token} file {path} is missing"));
        } else if let Some(constant) = constant.filter(|constant| !constant.is_empty())
            && const_value(&root, constant, &file, 0) != Some(i128::from(*token))
        {
            errors.push(format!(
                "span map: token {token} is not `{constant}` in {path}"
            ));
        }
    }

    for (_, _, name, path) in FAMILIES {
        if !root.join(path).exists() {
            errors.push(format!(
                "span map: token family {name} file {path} is missing"
            ));
        }
    }

    verdict("token constants", &errors);
}

/// `re.findall(r"pub const ([A-Z_]+): u32 = 1 << (\d+);", text)`.
fn gate_bits(text: &str) -> Vec<(String, usize)> {
    let prefix = "pub const ";

    text.match_indices(prefix)
        .filter_map(|(at, _)| {
            let rest = &text[at + prefix.len()..];
            let length = rest
                .bytes()
                .take_while(|byte| byte.is_ascii_uppercase() || *byte == b'_')
                .count();
            let (name, rest) = rest.split_at(length);
            let rest = rest.strip_prefix(": u32 = 1 << ")?;
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let (bit, rest) = rest.split_at(digits);

            (length > 0 && rest.starts_with(';'))
                .then(|| bit.parse().ok().map(|bit| (name.to_owned(), bit)))
                .flatten()
        })
        .collect()
}

/// `GATE_BITS` is indexed by bit; retired bits keep their name there and have no constant.
#[test]
fn lazy_gate_bits() {
    let lazy = read_lossy(&root().join(LAZY));
    let bits = gate_bits(&lazy);
    let mut errors = Vec::new();

    assert!(!lazy.is_empty(), "{LAZY} is missing");

    for (name, bit) in bits {
        let name = name.to_lowercase().replace('_', "-");
        let reported = GATE_BITS.get(bit).copied();

        if reported != Some(name.as_str()) {
            let reported = reported.unwrap_or("nothing");
            errors.push(format!(
                "lazy.rs gate bit {bit} is {name}, surface_report reports {reported}"
            ));
        }
    }

    verdict("lazy gate bits", &errors);
}
