//! Command-line and value helpers shared by every program reading the config file.

use std::ffi::OsString;
use std::path::PathBuf;

/// A `yes` or `no` setting value.
pub fn yes_no(value: &str) -> Option<bool> {
    match value {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// The path of a lone `--config FILE` argument, or `None` without arguments.
///
/// `usage` is the error for any other argument.
pub fn config_flag(
    args: impl IntoIterator<Item = OsString>,
    usage: &'static str,
) -> Result<Option<PathBuf>, &'static str> {
    let mut args = args.into_iter();

    match args.next() {
        None => Ok(None),
        Some(flag) if flag == "--config" => {
            let path = args.next().ok_or("missing config file")?;

            if args.next().is_some() {
                return Err("unexpected argument");
            }

            Ok(Some(path.into()))
        }
        _ => Err(usage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flag(args: &[&str]) -> Result<Option<PathBuf>, &'static str> {
        config_flag(args.iter().map(OsString::from), "usage")
    }

    #[test]
    fn config_flag_takes_one_path_or_nothing() {
        assert_eq!(flag(&[]), Ok(None));
        assert_eq!(flag(&["--config", "a"]), Ok(Some("a".into())));
        assert_eq!(flag(&["--config"]), Err("missing config file"));
        assert_eq!(flag(&["--config", "a", "b"]), Err("unexpected argument"));
        assert_eq!(flag(&["a"]), Err("usage"));
    }

    #[test]
    fn yes_no_accepts_only_the_two_words() {
        assert_eq!(yes_no("yes"), Some(true));
        assert_eq!(yes_no("no"), Some(false));
        assert_eq!(yes_no("on"), None);
    }
}
