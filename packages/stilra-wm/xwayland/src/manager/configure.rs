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

impl super::Manager {
    pub(super) fn notify_configure_denied(
        &mut self,
        window: u32,
        rect: wm_core_api::layout::Rect,
    ) -> std::io::Result<()> {
        // ICCCM requires a synthetic ConfigureNotify when a tiled request is denied.
        let mut notify = [0; 32];
        notify[0] = 22;
        notify[4..8].copy_from_slice(&window.to_le_bytes());
        notify[8..12].copy_from_slice(&window.to_le_bytes());

        for (dst, value) in notify[16..24]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip([rect.x, rect.y, rect.w, rect.h])
        {
            dst.copy_from_slice(&(value as u16).to_le_bytes());
        }

        self.conn.send_event(window, 1 << 17, &notify)?;
        Ok(())
    }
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
