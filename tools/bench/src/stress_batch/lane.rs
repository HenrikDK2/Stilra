//! A batch owns its lane across preflight, screening and refinement.

use crate::common::{Result, repo};
use crate::lane::Lease;

pub fn acquire(lane: &str) -> Result<Lease> {
    crate::stress_ref::validate_lane(lane)?;
    Lease::acquire(&repo::root().join(format!(".target/stress-batch/lane-{lane}.lock")))
}
