#[derive(Default)]
pub(super) struct Availability {
    program: Option<String>,
    state: State,
}

#[derive(Default)]
enum State {
    Pending,
    Found,
    #[default]
    Missing,
}

impl Availability {
    /// Refresh the selected program without discarding its last known result.
    pub(super) fn lookup(&mut self, command: &[String]) -> Option<String> {
        let program = command.first().filter(|program| !program.is_empty());

        if self.program.as_ref() != program {
            self.program = program.cloned();
            self.state = if program.is_some() {
                State::Pending
            } else {
                State::Missing
            };
        }

        self.program.clone()
    }

    /// Discovery is a menu hint; the operation worker validates the executable.
    /// Pending discovery, including a rejected initial request, must not block an action.
    pub(super) fn allows_action(&self) -> bool {
        matches!(self.state, State::Pending | State::Found)
    }

    pub(super) fn resolve(&mut self, program: &str, found: bool) -> bool {
        if self.program.as_deref() != Some(program) {
            return false;
        }

        self.state = if found { State::Found } else { State::Missing };

        true
    }
}

#[cfg(test)]
mod tests;
