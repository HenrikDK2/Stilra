//! Shape plans and shaping buffers reused across runs.
//!
//! The shaping library builds a plan (feature and lookup selection) on every call that
//! passes none. A font keeps the plans it has built, matched the library's own way by
//! script, direction, language, features and, where lookups depend on it, variation
//! location. Faces are made anew for each label, so they share them.

use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
};

/// Plans kept per font; tabular runs add one per digit-group count.
const CAPACITY: usize = 16;

#[derive(Default)]
pub(crate) struct PlanCache(Mutex<Vec<Arc<harfrust::ShapePlan>>>);

impl PlanCache {
    /// The left-to-right plan for `font` and the run's properties, built on first use.
    pub(crate) fn get(
        &self,
        font: &harfrust::Font,
        script: Option<harfrust::Script>,
        language: Option<&harfrust::Language>,
        features: &[harfrust::Feature],
    ) -> Arc<harfrust::ShapePlan> {
        let direction = harfrust::Direction::LeftToRight;
        let key = harfrust::ShapePlanKey::new(font, script, direction)
            .language(language)
            .features(features);
        let mut plans = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        if let Some(plan) = plans.iter().find(|plan| key.matches(plan)) {
            return plan.clone();
        }

        let plan = Arc::new(harfrust::ShapePlan::new(
            font, direction, script, language, features,
        ));
        if plans.len() == CAPACITY {
            plans.remove(0);
        }
        plans.push(plan.clone());

        plan
    }
}

thread_local! {
    static BUFFER: RefCell<Option<harfrust::Buffer>> = const { RefCell::new(None) };
}

/// A cleared buffer kept per thread; give it back with [`put_buffer`].
pub(crate) fn take_buffer() -> harfrust::Buffer {
    let mut buffer = BUFFER.with_borrow_mut(Option::take).unwrap_or_default();
    buffer.clear();

    buffer
}

pub(crate) fn put_buffer(buffer: harfrust::Buffer) {
    BUFFER.with_borrow_mut(|slot| *slot = Some(buffer));
}
