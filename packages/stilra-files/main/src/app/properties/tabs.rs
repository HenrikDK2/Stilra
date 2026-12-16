use super::{State, TABS};

impl State {
    /// Labels and page indexes of the tabs shown; Details hides when it has no content.
    pub(super) fn visible_tabs(&self) -> (Vec<&'static str>, Vec<usize>) {
        let order: Vec<usize> = (0..TABS.len())
            .filter(|&tab| tab != 2 || self.details_visible())
            .collect();

        (order.iter().map(|&tab| TABS[tab]).collect(), order)
    }

    pub(super) fn tab_position(&self) -> usize {
        self.visible_tabs()
            .1
            .iter()
            .position(|&tab| tab == self.tab)
            .unwrap_or(0)
    }

    pub(super) fn normalize_tab(&mut self) {
        self.tab = self.visible_tabs().1[self.tab_position()];
    }
}
