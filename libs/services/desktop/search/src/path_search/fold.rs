//! Zero-dependency case and diacritic folding shared across Seek and Files search.

/// Fold case and strip Latin, Vietnamese, Greek and Cyrillic diacritics (precomposed and
/// combining marks) for search matching.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else if is_combining_mark(ch) {
            continue;
        } else if let Some(mapped) = fold_diacritic(ch) {
            out.push_str(mapped);
        } else {
            out.extend(ch.to_lowercase());
        }
    }

    out
}

/// Exact UTF-8 byte length that [`fold`] emits for `ch`, with zero allocations.
pub(crate) fn folded_char_len(ch: char) -> usize {
    if ch.is_ascii() {
        1
    } else if is_combining_mark(ch) {
        0
    } else if let Some(mapped) = fold_diacritic(ch) {
        mapped.len()
    } else {
        ch.to_lowercase().map(char::len_utf8).sum()
    }
}

fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

fn fold_diacritic(ch: char) -> Option<&'static str> {
    Some(match ch {
        'À'..='Å' | 'à'..='å' | 'Ā'..='ą' | 'Ǎ' | 'ǎ' | 'Ǻ' | 'ǻ' | '\u{1EA0}'..='\u{1EB7}' => {
            "a"
        }
        'Æ' | 'æ' | 'Ǣ' | 'ǣ' => "ae",
        'Ç' | 'ç' | 'Ć'..='č' => "c",
        'Ð' | 'ð' | 'Ď'..='đ' => "d",
        'È'..='Ë' | 'è'..='ë' | 'Ē'..='ě' | '\u{1EB8}'..='\u{1EC7}' => "e",
        'Ĝ'..='ģ' | 'Ǧ' | 'ǧ' => "g",
        'Ĥ'..='ħ' => "h",
        'Ì'..='Ï' | 'ì'..='ï' | 'Ĩ'..='ı' | 'Ǐ' | 'ǐ' | '\u{1EC8}'..='\u{1ECB}' => "i",
        'Ĳ' | 'ĳ' => "ij",
        'Ĵ' | 'ĵ' => "j",
        'Ķ' | 'ķ' | 'ĸ' => "k",
        'Ĺ'..='ł' => "l",
        'Ñ' | 'ñ' | 'Ń'..='ň' => "n",
        'Ò'..='Ö'
        | 'Ø'
        | 'ò'..='ö'
        | 'ø'
        | 'Ō'..='ő'
        | 'Ơ'
        | 'ơ'
        | 'Ǒ'
        | 'ǒ'
        | 'Ǿ'
        | 'ǿ'
        | '\u{1ECC}'..='\u{1EE3}' => "o",
        'Œ' | 'œ' => "oe",
        'Ŕ'..='ř' => "r",
        'Ś'..='š' | 'Ș' | 'ș' => "s",
        'ß' | 'ẞ' => "ss",
        'Ţ'..='ŧ' | 'Ț' | 'ț' => "t",
        'Ù'..='Ü' | 'ù'..='ü' | 'Ũ'..='ų' | 'Ư' | 'ư' | 'Ǔ'..='ǜ' | '\u{1EE4}'..='\u{1EF1}' => {
            "u"
        }
        'Ŵ' | 'ŵ' => "w",
        'Ý' | 'ý' | 'ÿ' | 'Ŷ'..='Ÿ' | '\u{1EF2}'..='\u{1EF9}' => "y",
        'Ź'..='ž' => "z",
        'Ά' | 'ά' => "α",
        'Έ' | 'έ' => "ε",
        'Ή' | 'ή' => "η",
        'Ί' | 'ί' | 'Ϊ' | 'ϊ' | 'ΐ' => "ι",
        'Ό' | 'ό' => "ο",
        'Ύ' | 'ύ' | 'Ϋ' | 'ϋ' | 'ΰ' => "υ",
        'Ώ' | 'ώ' => "ω",
        'Ё' | 'ё' => "е",
        'Й' | 'й' => "и",
        'Ї' | 'ї' => "і",
        'Ѓ' | 'ѓ' => "г",
        'Ќ' | 'ќ' => "к",
        _ => return None,
    })
}
