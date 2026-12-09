//! Sanitising of client ConfigureRequest values.

/// ConfigureWindow value mask, cleaned of what the server would refuse: unknown bits,
/// zero width/height and a stack mode above 4 (a client's request is untrusted).
pub(super) fn valid_configure_mask(mut mask: u16, width: u16, height: u16, stack_mode: u8) -> u16 {
    mask &= 0x7f;

    if width == 0 {
        mask &= !4;
    }

    if height == 0 {
        mask &= !8;
    }

    if stack_mode > 4 {
        mask &= !0x40;
    }

    mask
}

#[cfg(test)]
mod tests {
    use super::valid_configure_mask;

    #[test]
    fn forged_configure_requests_are_cleaned() {
        assert_eq!(valid_configure_mask(0xffff, 0, 0, 9), 0x33);
        assert_eq!(valid_configure_mask(0x7f, 5, 5, 4), 0x7f);
    }
}
