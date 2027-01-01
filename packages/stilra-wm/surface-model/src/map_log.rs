//! What the map log tracks of one surface. No `State`.

#[derive(Default)]
pub struct SurfaceLog {
    pub committed: bool,
    pub deadline: Option<u64>,
}
