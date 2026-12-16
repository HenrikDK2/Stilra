use std::{
    process::Child,
    time::{Duration, Instant},
};

/// Longest teardown wait before the child is killed.
const GRACE: Duration = Duration::from_secs(2);

/// A child that ends with its stdin pipe. Dropping closes the pipe and waits, so the
/// child is gone before this process exits and its own peers (the session bus) can
/// outlive it; a bare `Child` drop leaves it to race the bus teardown.
pub struct Lifetime(Child);

impl Lifetime {
    pub fn new(child: Child) -> Self {
        Self(child)
    }
}

impl Drop for Lifetime {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let deadline = Instant::now() + GRACE;

        while matches!(self.0.try_wait(), Ok(None)) {
            if Instant::now() >= deadline {
                let _ = self.0.kill();
                let _ = self.0.wait();
                break;
            }

            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Lifetime;
    use std::process::{Command, Stdio};

    fn child(script: &str) -> Lifetime {
        let child = Command::new("sh")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();

        Lifetime::new(child)
    }

    #[test]
    fn drop_waits_for_the_child_to_finish_shutting_down() {
        let marker = std::env::temp_dir().join(format!("stilra-lifetime-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let guard = child(&format!(
            "cat >/dev/null; sleep 0.3; touch {}",
            marker.display()
        ));
        drop(guard);
        assert!(
            marker.exists(),
            "child still running after the guard dropped"
        );
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn drop_kills_a_child_that_ignores_the_closed_pipe() {
        let started = std::time::Instant::now();
        drop(child("sleep 30"));
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }
}
