use stilra_app::ui::interact::Ease;

/// Eased enabled state per header button; rests at the first state it sees.
#[derive(Default)]
pub(super) struct EnabledEases(Option<[Ease; 6]>);

impl EnabledEases {
    /// Eased amounts (0 disabled, 1 enabled) and whether another frame is needed.
    pub fn advance(&mut self, enabled: [bool; 6], now: u64, animate: bool) -> ([f32; 6], bool) {
        let eases = self.0.get_or_insert_with(|| enabled.map(Ease::resting));

        for (ease, on) in eases.iter_mut().zip(enabled) {
            ease.set(on, now);
        }

        let sample = if animate { now } else { u64::MAX };

        (
            eases.map(|ease| ease.amount(sample)),
            animate && eases.iter().any(|ease| ease.moving(now)),
        )
    }
}
