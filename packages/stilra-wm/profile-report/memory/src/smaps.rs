//! `/proc/self/smaps` parsing.

/// One `/proc/self/smaps` mapping with the counters this report uses.
#[derive(Default)]
pub(super) struct Vma {
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) perms: [u8; 4],
    pub(super) offset: u64,
    pub(super) inode: u64,
    pub(super) path: String,
    pub(super) rss: u64,
    pub(super) pss: u64,
    pub(super) pss_anon: u64,
    pub(super) pss_shmem: u64,
    pub(super) private: u64,
    pub(super) swap: u64,
}

impl Vma {
    pub(super) fn anonymous(&self) -> bool {
        self.path.is_empty()
    }

    pub(super) fn private_rw(&self) -> bool {
        self.perms[0] == b'r' && self.perms[1] == b'w' && self.perms[3] == b'p'
    }

    pub(super) fn guard(&self) -> bool {
        self.anonymous() && self.perms[0] == b'-' && self.perms[1] == b'-'
    }

    pub(super) fn size(&self) -> u64 {
        self.end - self.start
    }
}

pub(super) fn parse(text: &str) -> Vec<Vma> {
    let mut vmas: Vec<Vma> = Vec::new();

    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        let first = words.next().unwrap_or("");
        // Counter lines (most of each mapping's lines) start upper case; skip the '-' scan there.
        let range = if first.starts_with(|c: char| c.is_ascii_uppercase()) {
            None
        } else {
            first.split_once('-')
        };

        if let Some((start, end)) = range
            && let (Ok(start), Ok(end)) =
                (u64::from_str_radix(start, 16), u64::from_str_radix(end, 16))
        {
            let perms = words.next().unwrap_or("----").as_bytes();
            let offset = words
                .next()
                .and_then(|word| u64::from_str_radix(word, 16).ok())
                .unwrap_or(0);
            let _device = words.next();
            let inode = words.next().and_then(|word| word.parse().ok()).unwrap_or(0);
            // Joined in place: a `Vec` of words would be a second allocation per mapping.
            let mut path = words.next().map(str::to_owned).unwrap_or_default();
            for word in words {
                path.push(' ');
                path.push_str(word);
            }

            let mut vma = Vma {
                start,
                end,
                offset,
                inode,
                path,
                ..Vma::default()
            };

            for (slot, byte) in vma.perms.iter_mut().zip(perms) {
                *slot = *byte;
            }

            vmas.push(vma);
        } else if let Some(vma) = vmas.last_mut() {
            let kib = words.next().and_then(|word| word.parse::<u64>().ok());
            let Some(kib) = kib else {
                continue;
            };

            match first {
                "Rss:" => vma.rss = kib,
                "Pss:" => vma.pss = kib,
                "Pss_Anon:" => vma.pss_anon = kib,
                "Pss_Shmem:" => vma.pss_shmem = kib,
                "Private_Clean:" | "Private_Dirty:" => vma.private += kib,
                "Swap:" => vma.swap = kib,
                _ => {}
            }
        }
    }

    vmas
}
