/// Nextest unions multiple -E arguments. Intersect that union with our mandatory exclusions.
pub(super) fn append_filters(
    command: &mut Vec<String>,
    terms: &mut Vec<String>,
    filters: &[String],
) {
    let mut expressions = Vec::new();
    let mut args = filters.iter();
    while let Some(arg) = args.next() {
        let filter = if matches!(arg.as_str(), "-E" | "--filterset" | "--expr") {
            args.next().map(String::as_str)
        } else {
            arg.strip_prefix("--filterset=")
                .or_else(|| arg.strip_prefix("--expr="))
                .or_else(|| arg.strip_prefix("-E").map(|v| v.trim_start_matches('=')))
        };

        if let Some(value) = filter {
            expressions.push(format!("({value})"));
        } else {
            command.push(arg.clone());
        }
    }

    if !expressions.is_empty() {
        terms.push(format!("({})", expressions.join(" | ")));
    }
    if !terms.is_empty() {
        command.extend(["-E".to_string(), terms.join(" & ")]);
    }
}

/// Owners without tests must still reach the consumer phase when a priority file is present.
pub(super) fn selects_tests(filters: &[String]) -> bool {
    let mut args = filters.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tool-config-file" | "--profile" | "-P" => {
                args.next();
            }
            option
                if option.starts_with("--tool-config-file=")
                    || option.starts_with("--profile=") => {}
            _ => return true,
        }
    }
    false
}
