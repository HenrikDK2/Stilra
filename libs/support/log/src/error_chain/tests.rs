use super::ErrorChain;
use std::{fmt, io};

#[derive(Debug)]
struct WrappedError {
    label: &'static str,
    inner: Box<dyn std::error::Error>,
}

impl fmt::Display for WrappedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label)
    }
}

impl std::error::Error for WrappedError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.inner.as_ref())
    }
}

#[derive(Debug)]
struct SelfCycleError;

impl fmt::Display for SelfCycleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("loop")
    }
}

impl std::error::Error for SelfCycleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&SelfCycleError)
    }
}

#[test]
fn formats_single_error_and_nested_os_error_chain() {
    let root = io::Error::from_raw_os_error(2);
    let single = format!("{}", ErrorChain(&root));
    assert!(single.contains("(os error 2)"), "{single}");
    assert!(!single.contains(" -> "));

    let middle = WrappedError {
        label: "open config",
        inner: Box::new(root),
    };
    let outer = WrappedError {
        label: "startup failed",
        inner: Box::new(middle),
    };

    let formatted = format!("{}", ErrorChain(&outer));
    assert!(
        formatted.starts_with("startup failed -> open config -> "),
        "{formatted}"
    );
    assert!(formatted.contains("(os error 2)"), "{formatted}");

    let debug = format!("{:?}", ErrorChain(&outer));
    assert_eq!(debug, format!("\"{formatted}\""));
}

#[test]
fn bounds_cyclic_error_chains() {
    let err = SelfCycleError;
    let formatted = format!("{}", ErrorChain(&err));
    assert!(formatted.ends_with(" -> <chain truncated>"), "{formatted}");
}
