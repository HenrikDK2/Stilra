//! GTK icon-theme cache bytes for the inherited panel icon.

use std::collections::BTreeMap;

const PNG_FLAG: u16 = 4;
const BUCKETS: usize = 3;

pub(super) fn inherited_icon() -> Vec<u8> {
    let icons = BTreeMap::from([("inherited-app", vec![(0, PNG_FLAG)])]);

    icon_cache(&["32x32/apps"], &icons)
}

fn gtk_hash(name: &str) -> u32 {
    name.chars().fold(0u32, |value, character| {
        value.wrapping_mul(31).wrapping_add(character as u32)
    })
}

fn word(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_be_bytes());
}

fn zero_terminated(out: &mut Vec<u8>, text: &str) {
    out.extend(text.as_bytes());
    out.push(0);
}

fn icon_cache(directories: &[&str], icons: &BTreeMap<&str, Vec<(u16, u16)>>) -> Vec<u8> {
    let table = 12;
    let chains = table + 4 + 4 * BUCKETS;
    let images = chains + 12 * icons.len();
    let strings = images + icons.values().map(|list| 4 + 8 * list.len()).sum::<usize>();
    let names: usize = icons.keys().map(|name| name.len() + 1).sum();
    let directory_table = strings + names;
    let directory_strings = directory_table + 4 + 4 * directories.len();
    let (mut image_at, mut name_at) = (images, strings);
    let mut heads = [u32::MAX; BUCKETS];
    let mut chain_entries = Vec::new();
    let mut image_lists = Vec::new();

    for (index, (name, list)) in icons.iter().enumerate() {
        let bucket = gtk_hash(name) as usize % BUCKETS;
        word(&mut chain_entries, heads[bucket]);
        word(&mut chain_entries, name_at as u32);
        word(&mut chain_entries, image_at as u32);
        heads[bucket] = (chains + 12 * index) as u32;
        word(&mut image_lists, list.len() as u32);

        for (directory, flags) in list {
            image_lists.extend(directory.to_be_bytes());
            image_lists.extend(flags.to_be_bytes());
            word(&mut image_lists, 0);
        }

        image_at += 4 + 8 * list.len();
        name_at += name.len() + 1;
    }

    let mut out = Vec::new();
    out.extend(1u16.to_be_bytes());
    out.extend(0u16.to_be_bytes());
    word(&mut out, table as u32);
    word(&mut out, directory_table as u32);
    word(&mut out, BUCKETS as u32);

    for head in heads {
        word(&mut out, head);
    }

    out.extend(chain_entries);
    out.extend(image_lists);

    for name in icons.keys() {
        zero_terminated(&mut out, name);
    }

    word(&mut out, directories.len() as u32);
    let mut cursor = directory_strings;

    for directory in directories {
        word(&mut out, cursor as u32);
        cursor += directory.len() + 1;
    }

    for directory in directories {
        zero_terminated(&mut out, directory);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_follows_the_gtk_recurrence() {
        assert_eq!(gtk_hash("a"), 97);
        assert_eq!(gtk_hash("ab"), 97 * 31 + 98);
    }

    #[test]
    fn cache_header_and_size_are_consistent() {
        let icons = BTreeMap::from([("x", vec![(0, PNG_FLAG)])]);
        let bytes = icon_cache(&["d"], &icons);

        assert_eq!(&bytes[..4], [0, 1, 0, 0]);
        // header, buckets, chain, image list, name and directory table/string
        assert_eq!(bytes.len(), 12 + 16 + 12 + 12 + 2 + 4 + 4 + 2);
    }
}
