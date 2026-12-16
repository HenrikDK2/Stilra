//! Small argument parser: positionals, `--name value` / `--name=value` options, boolean flags.

use crate::common::Result;

#[derive(Default)]
pub struct Args {
    pub positional: Vec<String>,
    options: Vec<(String, String)>,
    flags: Vec<String>,
}

impl Args {
    /// `valued` options take one value; `flags` take none. Names include the leading dashes.
    /// A bare `--` ends option parsing.
    pub fn parse(args: &[String], valued: &[&str], flags: &[&str]) -> Result<Args> {
        let mut out = Args::default();
        let mut index = 0;
        let mut rest_positional = false;

        while index < args.len() {
            let arg = &args[index];
            index += 1;

            if rest_positional || !arg.starts_with('-') || arg == "-" {
                out.positional.push(arg.clone());
            } else if arg == "--" {
                rest_positional = true;
            // perf-ok: small bounded `flags`; linear scan beats building an index
            } else if flags.contains(&arg.as_str()) {
                out.flags.push(arg.clone());
            } else {
                let (name, inline) = match arg.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (arg.as_str(), None),
                };

                // perf-ok: small bounded `valued`; linear scan beats building an index
                if !valued.contains(&name) {
                    return Err(format!("unrecognized argument: {arg}"));
                }

                let value = match inline {
                    Some(value) => value,
                    None => {
                        index += 1;
                        args.get(index - 1)
                            .cloned()
                            .ok_or_else(|| format!("{name} needs a value"))?
                    }
                };

                out.options.push((name.to_string(), value));
            }
        }

        Ok(out)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }

    /// Last value given for an option.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// All values given for a repeatable option, in order.
    pub fn values(&self, name: &str) -> Vec<&str> {
        self.options
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }

    pub fn number(&self, name: &str, default: usize) -> Result<usize> {
        match self.value(name) {
            None => Ok(default),
            Some(text) => text
                .parse()
                .map_err(|_| format!("{name}: invalid number {text:?}")),
        }
    }
}
