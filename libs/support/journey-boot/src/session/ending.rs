//! How a case's desktop ends: its verdict, and that nothing outlives the sandbox.
use super::{Desktop, Sandbox};
use std::fmt::Write as _;
use std::io;

impl Desktop {
    /// End the sandbox after a case. A failure gains the tail of each of `logs` (name and
    /// bytes); a success becomes one when a process outlived the sandbox.
    pub fn finish<T>(self, result: io::Result<T>, logs: &[(&str, usize)]) -> io::Result<T> {
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                let mut text = error.to_string();

                for &(name, bytes) in logs {
                    let _ = write!(text, "\n--- {name}\n{}", self.log_tail(name, bytes));
                }

                let _ = self.teardown();
                return Err(io::Error::new(error.kind(), text));
            }
        };

        match self.teardown()?.len() {
            0 => Ok(value),
            leftovers => Err(io::Error::other(format!(
                "{leftovers} processes outlived the sandbox"
            ))),
        }
    }

    /// End the sandbox; return the pids that outlived it (the pilot requires none).
    pub fn teardown(mut self) -> io::Result<Vec<u32>> {
        self.control = None;
        self.agent = None;
        let leftovers = self
            .sandbox
            .take()
            .map_or_else(|| Ok(Vec::new()), Sandbox::teardown)?;
        self._pulse = None;

        Ok(leftovers)
    }
}

impl Drop for Desktop {
    /// A failed case still ends its sandbox; [`Desktop::teardown`] is the checked path.
    fn drop(&mut self) {
        self.control = None;
        self.agent = None;

        if let Some(sandbox) = self.sandbox.take() {
            let _ = sandbox.teardown();
        }

        self._pulse = None;
    }
}
