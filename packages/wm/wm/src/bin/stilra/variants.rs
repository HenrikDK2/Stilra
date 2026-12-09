//! The variants `hdr compare` shows, the status it reads back and the restore of the
//! starting state.

use crate::request;

/// The card does not take answers before this long after it appeared.
pub(super) const SETTLE_SECONDS: u32 = 6;
pub(super) const MIN_WHITE: u32 = 80;

/// InfoFrame static-metadata variants of `hdr metadata`; `content` is the default.
pub(super) const CONTENT: &str = "content";
pub(super) const METADATA: [&str; 3] = [CONTENT, "none", "capped"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Variant {
    pub(super) id: String,
    pub(super) hdr: bool,
    /// SDR white nits in HDR mode; `None` leaves it as it is (SDR).
    pub(super) white: Option<u32>,
    /// `hdr metadata` variant; `None` in SDR.
    pub(super) metadata: Option<&'static str>,
}

/// SDR, then HDR at 100 % white with every metadata variant, then 75 % and 50 %
/// white with content metadata.
pub(super) fn variants(white: u32) -> Vec<Variant> {
    let mut list = vec![Variant {
        id: "sdr".into(),
        hdr: false,
        white: None,
        metadata: None,
    }];
    let at = |percent: u32| (white * percent / 100).max(MIN_WHITE);

    for metadata in METADATA {
        list.push(Variant {
            id: if metadata == CONTENT {
                "hdr-white100".into()
            } else {
                format!("hdr-white100-{metadata}")
            },
            hdr: true,
            white: Some(at(100)),
            metadata: Some(metadata),
        });
    }

    for percent in [75, 50] {
        list.push(Variant {
            id: format!("hdr-white{percent}"),
            hdr: true,
            white: Some(at(percent)),
            metadata: Some(CONTENT),
        });
    }

    list
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Status {
    pub(super) hdr: bool,
    pub(super) white: u32,
}

/// `mode=HDR white=400 nits ...` or `mode=SDR ... hdr-white=400 nits ...`.
pub(super) fn parse_status(text: &str) -> Result<Status, String> {
    if let Some(reason) = text.split("hdr-capable=no").nth(1) {
        return Err(format!(
            "output is not HDR-capable{}",
            reason.lines().next().unwrap_or("")
        ));
    }

    let hdr = text.contains("mode=HDR");
    let white = text
        .split_whitespace()
        .find_map(|word| {
            word.strip_prefix("white=")
                .or(word.strip_prefix("hdr-white="))
                .and_then(|nits| nits.parse().ok())
        })
        .ok_or("cannot read the SDR white from hdr status")?;

    Ok(Status { hdr, white })
}

/// `runtime=capped bytes=...` of the `infoframe` line of `hdr status --verbose`.
pub(super) fn infoframe(status: &str) -> Option<&str> {
    status
        .lines()
        .find_map(|line| line.trim().strip_prefix("infoframe "))
}

/// Puts the starting mode, white and metadata variant back when dropped.
pub(super) struct Restore {
    pub(super) output: String,
    pub(super) start: Status,
    pub(super) now: Status,
    /// `hdr metadata` variant in force; a mode switch resets it to content.
    pub(super) metadata: &'static str,
}

impl Restore {
    pub(super) fn set(
        &mut self,
        hdr: bool,
        white: Option<u32>,
        metadata: Option<&'static str>,
    ) -> Result<String, String> {
        let output = &self.output;

        if hdr != self.now.hdr {
            request(&format!("hdr {}{output}", if hdr { "on" } else { "off" }))?;
            self.now.hdr = hdr;
            self.metadata = CONTENT;
        }

        if let Some(nits) = white.filter(|nits| *nits != self.now.white) {
            request(&format!("hdr white {nits}{output}"))?;
            self.now.white = nits;
        }

        if let Some(mode) = metadata.filter(|mode| hdr && *mode != self.metadata) {
            request(&format!("hdr metadata {mode}{output}"))?;
            self.metadata = mode;
        }

        request(&format!("hdr status --verbose{output}"))
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let (hdr, white) = (self.start.hdr, self.start.white);

        // Metadata and white first, in the mode we are in: a mode switch is a modeset.
        let now = self.now.hdr;
        let result = self
            .set(now, Some(white), Some(CONTENT))
            .and_then(|_| self.set(hdr, None, None));

        match result {
            Ok(status) => println!("restored: {status}"),
            Err(error) => eprintln!("stilra: could not restore the starting mode: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_follow_the_starting_white() {
        let ids: Vec<_> = variants(400)
            .iter()
            .map(|v| (v.id.clone(), v.hdr, v.white, v.metadata))
            .collect();

        assert_eq!(
            ids,
            [
                ("sdr".to_owned(), false, None, None),
                ("hdr-white100".to_owned(), true, Some(400), Some("content")),
                (
                    "hdr-white100-none".to_owned(),
                    true,
                    Some(400),
                    Some("none")
                ),
                (
                    "hdr-white100-capped".to_owned(),
                    true,
                    Some(400),
                    Some("capped")
                ),
                ("hdr-white75".to_owned(), true, Some(300), Some("content")),
                ("hdr-white50".to_owned(), true, Some(200), Some("content")),
            ]
        );
        assert_eq!(variants(100)[5].white, Some(80), "the ctl floor is 80 nits");
    }

    #[test]
    fn infoframe_line_is_read_from_the_verbose_status() {
        let text =
            "DP-1: mode=HDR white=300 nits\n  peak 400\n  infoframe runtime=capped bytes=00 01";

        assert_eq!(infoframe(text), Some("runtime=capped bytes=00 01"));
        assert_eq!(infoframe("DP-1: mode=SDR"), None);
    }

    #[test]
    fn status_reads_both_modes() {
        let hdr = "DP-1: mode=HDR white=350 nits (source edid) peak=1000";
        let sdr = "DP-1: mode=SDR white=panel (OSD) hdr-white=300 nits (source default)";

        assert_eq!(
            parse_status(hdr),
            Ok(Status {
                hdr: true,
                white: 350
            })
        );
        assert_eq!(
            parse_status(sdr),
            Ok(Status {
                hdr: false,
                white: 300
            })
        );
        assert!(parse_status("DP-1: mode=SDR hdr-capable=no (EDID)").is_err());
    }
}
