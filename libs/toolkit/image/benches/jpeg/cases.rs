/// Generate the next RGB buffer only after the previous benchmark has run.
pub fn cases(
    mut smooth: impl FnMut() -> Vec<[u8; 3]>,
) -> impl Iterator<Item = (&'static str, Vec<[u8; 3]>)> {
    ["smooth", "noisy"].into_iter().map(move |name| {
        let mut pixels = smooth();
        if name == "noisy" {
            let mut state = 0x2545_f491_u32;
            for channel in pixels.iter_mut().flatten() {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *channel = channel
                    .saturating_add((state % 48) as u8)
                    .saturating_sub(24);
            }
        }
        (name, pixels)
    })
}
