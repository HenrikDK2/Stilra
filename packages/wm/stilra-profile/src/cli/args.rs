//! The argparse subset `cli.py` uses, with its exact usage, help and error texts.

use std::collections::BTreeMap;

pub type Check = fn(&str) -> Result<(), String>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A positional argument (`nargs=None`).
    Positional,
    /// `store_true` / `store_false`: the stored value.
    Flag(bool),
    /// One value.
    One,
    /// `nargs="+"`.
    Many,
}

pub struct Arg {
    /// Option strings; a positional has none and is named by `dest`.
    pub flags: &'static [&'static str],
    pub dest: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub check: Option<Check>,
    /// Mutually exclusive group, if any.
    pub group: Option<u8>,
}

pub struct Spec {
    pub prog: &'static str,
    pub usage: &'static str,
    pub help: &'static str,
    pub args: &'static [Arg],
}

/// How argparse ends the process early.
pub enum Exit {
    /// `-h`: help on stdout, exit 0.
    Help(String),
    /// Usage and `PROG: error: MESSAGE` on stderr, exit 2.
    Error(String),
}

pub fn error(usage: &str, prog: &str, message: &str) -> Exit {
    Exit::Error(format!("{usage}\n{prog}: error: {message}\n"))
}

#[derive(Default)]
pub struct Parsed {
    values: BTreeMap<&'static str, Vec<String>>,
    flags: BTreeMap<&'static str, bool>,
    pub extras: Vec<String>,
}

impl Parsed {
    pub fn flag(&self, dest: &str) -> bool {
        self.flags.get(dest).copied().unwrap_or(false)
    }

    pub fn one(&self, dest: &str) -> Option<&str> {
        self.values
            .get(dest)
            .and_then(|values| values.last())
            .map(String::as_str)
    }

    pub fn many(&self, dest: &str) -> &[String] {
        self.values.get(dest).map_or(&[], Vec::as_slice)
    }
}

const HELP: [&str; 2] = ["-h", "--help"];

/// argparse `_negative_number_matcher`: `^-\d+$|^-\d*\.\d+$`.
fn negative(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('-') else {
        return false;
    };

    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());

    match rest.split_once('.') {
        None => !rest.is_empty() && digits(rest),
        Some((whole, fraction)) => digits(whole) && !fraction.is_empty() && digits(fraction),
    }
}

enum Class {
    Positional,
    /// Index into the arguments (`usize::MAX` for `-h`) and an explicit `=value`.
    Option(usize, Option<String>),
    Unknown,
}

fn flags_of(spec: &Spec, index: usize) -> &'static [&'static str] {
    if index == usize::MAX {
        &HELP
    } else {
        spec.args[index].flags
    }
}

fn lookup(spec: &Spec, flag: &str) -> Option<usize> {
    if HELP.contains(&flag) {
        return Some(usize::MAX);
    }

    spec.args.iter().position(|arg| arg.flags.contains(&flag))
}

fn classify(spec: &Spec, text: &str) -> Result<Class, Exit> {
    if !text.starts_with('-') || text == "-" {
        return Ok(Class::Positional);
    }

    if let Some(index) = lookup(spec, text) {
        return Ok(Class::Option(index, None));
    }

    let (name, explicit) = match text.split_once('=') {
        Some((name, value)) => (name, Some(value.to_owned())),
        None => (text, None),
    };

    if let Some(index) = lookup(spec, name) {
        return Ok(Class::Option(index, explicit));
    }

    if name.starts_with("--") {
        let mut found: Vec<(usize, &str)> = Vec::new();
        let all = std::iter::once(usize::MAX).chain(0..spec.args.len());

        for index in all {
            for flag in flags_of(spec, index) {
                if flag.starts_with(name) {
                    found.push((index, flag));
                }
            }
        }

        if found.len() > 1 {
            let names: Vec<&str> = found.iter().map(|(_, flag)| *flag).collect();
            let message = format!("ambiguous option: {name} could match {}", names.join(", "));
            return Err(error(spec.usage, spec.prog, &message));
        }

        if let Some((index, _)) = found.first() {
            return Ok(Class::Option(*index, explicit));
        }
    }

    if negative(text) || text.contains(' ') {
        return Ok(Class::Positional);
    }

    Ok(Class::Unknown)
}

fn consumable(spec: &Spec, text: &str) -> bool {
    text != "--" && matches!(classify(spec, text), Ok(Class::Positional))
}

fn name_of(arg: &Arg) -> String {
    if arg.flags.is_empty() {
        arg.dest.to_owned()
    } else {
        arg.flags.join("/")
    }
}

/// The values of one occurrence of `arg`, consuming following words from `args` at `at`.
fn take(
    spec: &Spec,
    arg: &Arg,
    explicit: Option<String>,
    args: &[String],
    at: &mut usize,
    parsed: &mut Parsed,
) -> Result<Vec<String>, Exit> {
    let name = name_of(arg);
    let fail = |message: String| error(spec.usage, spec.prog, &message);

    match arg.kind {
        Kind::Flag(value) => {
            if let Some(extra) = explicit {
                return Err(fail(format!(
                    "argument {name}: ignored explicit argument {}",
                    crate::py::repr_str(&extra)
                )));
            }

            parsed.flags.insert(arg.dest, value);
            Ok(Vec::new())
        }
        Kind::Positional => Ok(explicit.into_iter().collect()),
        Kind::One => match explicit {
            Some(value) => Ok(vec![value]),
            None if *at < args.len() && consumable(spec, &args[*at]) => {
                *at += 1;
                Ok(vec![args[*at - 1].clone()])
            }
            None => Err(fail(format!("argument {name}: expected one argument"))),
        },
        Kind::Many => {
            // An explicit `=value` is the only value.
            let greedy = explicit.is_none();
            let mut values: Vec<String> = explicit.into_iter().collect();

            while greedy && *at < args.len() && consumable(spec, &args[*at]) {
                values.push(args[*at].clone());
                *at += 1;
            }

            if values.is_empty() {
                return Err(fail(format!(
                    "argument {name}: expected at least one argument"
                )));
            }

            Ok(values)
        }
    }
}

/// argparse's per-value `type` checks and mutually exclusive groups for `spec.args[index]`.
fn validate(spec: &Spec, index: usize, values: &[String], seen: &[usize]) -> Result<(), Exit> {
    let arg = &spec.args[index];
    let name = name_of(arg);
    let fail = |message: String| error(spec.usage, spec.prog, &message);

    if let Some(check) = arg.check {
        for value in values {
            check(value).map_err(|message| fail(format!("argument {name}: {message}")))?;
        }
    }

    if !arg.flags.is_empty() {
        for other in seen {
            let conflict = &spec.args[*other];

            if *other != index && arg.group.is_some() && conflict.group == arg.group {
                return Err(fail(format!(
                    "argument {name}: not allowed with argument {}",
                    name_of(conflict)
                )));
            }
        }
    }

    Ok(())
}

/// `parse_known_args`: unknown options and surplus positionals land in `extras`.
pub fn parse(spec: &Spec, args: &[String]) -> Result<Parsed, Exit> {
    let mut parsed = Parsed::default();
    let mut seen: Vec<usize> = Vec::new();
    let positionals: Vec<usize> = (0..spec.args.len())
        .filter(|index| spec.args[*index].kind == Kind::Positional)
        .collect();
    let mut next_positional = 0;
    let mut dashdash = false;
    let mut at = 0;
    let fail = |message: String| error(spec.usage, spec.prog, &message);

    while at < args.len() {
        let text = &args[at];
        at += 1;

        if text == "--" && !dashdash {
            dashdash = true;
            continue;
        }

        let class = if dashdash {
            Class::Positional
        } else {
            classify(spec, text)?
        };

        let (index, explicit) = match class {
            Class::Positional => {
                let Some(index) = positionals.get(next_positional).copied() else {
                    parsed.extras.push(text.clone());
                    continue;
                };

                next_positional += 1;
                (index, Some(text.clone()))
            }
            Class::Unknown => {
                parsed.extras.push(text.clone());
                continue;
            }
            Class::Option(usize::MAX, _) => return Err(Exit::Help(spec.help.to_owned())),
            Class::Option(index, explicit) => (index, explicit),
        };

        let arg = &spec.args[index];
        let values = take(spec, arg, explicit, args, &mut at, &mut parsed)?;
        validate(spec, index, &values, &seen)?;
        seen.push(index);

        if !values.is_empty() {
            parsed.values.insert(arg.dest, values);
        }
    }

    let missing: Vec<String> = spec
        .args
        .iter()
        .enumerate()
        .filter(|(index, arg)| arg.required && !seen.contains(index))
        .map(|(_, arg)| name_of(arg))
        .collect();

    if !missing.is_empty() {
        return Err(fail(format!(
            "the following arguments are required: {}",
            missing.join(", ")
        )));
    }

    Ok(parsed)
}
