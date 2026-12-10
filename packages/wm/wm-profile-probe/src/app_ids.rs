//! Bounded record of the app id each surface id carried while the profiler ran,
//! so a saved profile names windows that have since closed.
use std::{cell::RefCell, collections::BTreeMap};
use stilra_trace::profile;

thread_local! {
    static APP_IDS: RefCell<BTreeMap<u64, String>> = RefCell::default();
}

pub fn remember(id: u32, app_id: Option<&str>) {
    if profile::enabled()
        && let Some(app_id) = app_id
        && app_id.len() <= 1024
    {
        APP_IDS.with_borrow_mut(|ids| {
            let id = u64::from(id);

            if ids.get(&id).is_some_and(|saved| saved == app_id) {
                return;
            }

            ids.insert(id, app_id.to_owned());

            if ids.len() > 4096 {
                ids.pop_first();
            }
        });
    }
}

/// Copy of every remembered app id, keyed by surface id.
pub fn snapshot() -> BTreeMap<u64, String> {
    APP_IDS.with_borrow(Clone::clone)
}

pub fn clear() {
    APP_IDS.with_borrow_mut(BTreeMap::clear);
}
