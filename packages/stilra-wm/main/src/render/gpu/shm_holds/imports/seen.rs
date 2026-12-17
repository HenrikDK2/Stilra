//! How often a buffer that is not imported yet was committed.

/// How often a buffer that is not imported yet was committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::render::gpu::shm_holds) enum Seen {
    /// Once, by the preparation of a commit that has not applied yet.
    Prepared,
    /// Once or more.
    Committed,
}

impl Seen {
    /// The state after one more sighting, and whether that sighting belongs to a
    /// second commit, where the buffer is worth an import. A commit is seen when it
    /// is prepared (`prepare`), when it applies, or both.
    pub(in crate::render::gpu::shm_holds) fn again(
        seen: Option<Self>,
        prepare: bool,
    ) -> (Self, bool) {
        match (seen, prepare) {
            (None, true) => (Self::Prepared, false),
            (None | Some(Self::Prepared), false) => (Self::Committed, false),
            (Some(Self::Prepared), true) | (Some(Self::Committed), _) => (Self::Committed, true),
        }
    }
}
