//! Reconcile the wm's `stilra:pixels` gauges with the kernel's `named:pixels` mapping class
//! (inlined from the Python `pixel_ledger.reconcile`).

use crate::common::json::Json;

const GAUGES: [&str; 8] = [
    "memory:Surface pixel copy",
    "memory:Surface DMA-BUF fallback image",
    "memory:Surface parked unscaled pixels",
    "memory:Surface CPU reader copy",
    "memory:SHM row-diff scratch",
    "memory:Software canvas",
    "memory:HDR output buffer",
    "memory:Pinned pixels awaiting the GPU",
];
const LIMIT: f64 = 0.05;
const PAGE: i64 = 4096;

pub struct Ledger {
    pub tracked_kib: i64,
    pub kernel_pss_kib: i64,
    pub within_limit: bool,
}

/// Tracked vs kernel bytes for `named:pixels`, or `None` without kernel classes.
pub fn reconcile(snapshot: &Json) -> Option<Ledger> {
    let classes = snapshot.get("kernel").get("classes").items();

    if classes.is_empty() {
        return None;
    }

    let row = classes
        .iter()
        .find(|r| r.get("class").as_str() == Some("named:pixels"));
    let pages: i64 = snapshot
        .get("categories")
        .items()
        .iter()
        .filter(|g| g.get("name").as_str().is_some_and(|n| GAUGES.contains(&n)))
        .filter_map(|g| g.get("bytes").as_f64())
        .filter(|bytes| *bytes != 0.0)
        // Each gauge is one mapping of whole pages: count it as the kernel does.
        .map(|bytes| (bytes as i64 + PAGE - 1) / PAGE)
        .sum();
    let tracked = pages * PAGE / 1024;
    let pss = row
        .and_then(|r| r.get("pss_kib").as_f64())
        .map_or(0, |v| v as i64);
    let gap = if pss != 0 {
        Some((tracked - pss) as f64 / pss as f64)
    } else if tracked == 0 {
        Some(0.0)
    } else {
        None
    };

    Some(Ledger {
        tracked_kib: tracked,
        kernel_pss_kib: pss,
        within_limit: gap.is_some_and(|g| g.abs() <= LIMIT),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(bytes: u64, pss: u64) -> Json {
        Json::parse(&format!(
            r#"{{"kernel": {{"classes": [{{"class": "named:pixels", "pss_kib": {pss}}}]}},
                "categories": [{{"name": "memory:Surface pixel copy", "bytes": {bytes}}},
                               {{"name": "memory:Other", "bytes": 99999}}]}}"#
        ))
        .unwrap()
    }

    #[test]
    fn counts_whole_pages_against_kernel_pss() {
        // 116 KiB scratch rounded up from 114 KiB stays a whole number of pages.
        let ledger = reconcile(&snapshot(114 * 1024, 116)).unwrap();
        assert_eq!((ledger.tracked_kib, ledger.kernel_pss_kib), (116, 116));
        assert!(ledger.within_limit);
    }

    #[test]
    fn gap_beyond_five_percent_fails() {
        assert!(!reconcile(&snapshot(1 << 20, 2048)).unwrap().within_limit);
    }

    #[test]
    fn no_kernel_classes_is_none() {
        assert!(reconcile(&Json::parse("{}").unwrap()).is_none());
    }
}
