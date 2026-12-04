use super::*;
fn suffix(i: usize) -> &'static str {
    match (i % 100, i % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}
fn column_index(name: &str, count: usize) -> Option<usize> {
    match (name, count) {
        ("left", 2 | 3) => Some(0),
        ("right", 2 | 3) => Some(count - 1),
        ("middle", 3) => Some(1),
        _ => {
            let end = name
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(name.len());
            let (number, ending) = name.split_at(end);
            let index = number.parse::<usize>().ok()?;
            (index > 0
                && index <= count
                && !number.starts_with('0')
                && (ending.is_empty() || ending == suffix(index)))
            .then(|| index - 1)
        }
    }
}
fn column_names(count: usize) -> Vec<String> {
    let mut names = Vec::new();
    if (2..=3).contains(&count) {
        names.extend(["left".into(), "right".into()]);
    }
    if count == 3 {
        names.push("middle".into())
    }
    for i in 1..=count {
        names.extend([i.to_string(), format!("{i}{}", suffix(i))]);
    }
    names
}
impl Block<'_> {
    pub(super) fn finish(self, c: &mut Config, errors: &mut Vec<Diagnostic>) {
        if self.kind == "app" && self.entries == 0 {
            errors.push(self.label.problem(EMPTY_APP));
        }
        let mut effects = super::super::app::Overrides::default();
        if matches!(self.kind, "window" | "app") {
            for (&key, &value) in &self.fields {
                match key {
                    "opacity" | "frost" => match value
                        .text
                        .strip_suffix('%')
                        .and_then(|v| v.parse::<u8>().ok())
                    {
                        Some(n @ 0..=100) if key == "opacity" => effects.opacity = Some(n),
                        Some(n @ 0..=100) => effects.frost = Some(n),
                        _ => errors.push(value.error("Enter a percentage.", "0% through 100%")),
                    },
                    "blur" => match value.text.parse() {
                        Ok(n) => effects.blur = Some(n),
                        Err(_) => {
                            errors.push(value.error("Enter a blur radius.", "0 through 65535"))
                        }
                    },

                    _ => {}
                }
            }
        }
        if self.kind == "window" {
            effects.apply(&mut c.window);
            return;
        }
        if self.kind == "app" {
            let mut app = App {
                effects,
                pattern: self.label.text.into(),
                ..Default::default()
            };
            for (key, value) in self.fields {
                match key {
                    "start" => match command_words(value.text) {
                        Ok(words) => app.start = Some(words),
                        Err(msg) => {
                            errors.push(value.error(msg, "a command with optional arguments"))
                        }
                    },
                    "delay" => {
                        let ns = [
                            ("ms", 1_000_000),
                            ("s", 1_000_000_000),
                            ("m", 60_000_000_000),
                        ]
                        .into_iter()
                        .find_map(|(unit, scale)| {
                            value
                                .text
                                .strip_suffix(unit)?
                                .parse::<u64>()
                                .ok()?
                                .checked_mul(scale)
                        });
                        match ns {
                            Some(ns) => app.delay = std::time::Duration::from_nanos(ns),
                            None => errors.push(
                                value.error("Enter a duration with its unit.", "500ms, 5s or 2m"),
                            ),
                        }
                    }
                    "workspace" => match value.text.parse::<usize>() {
                        Ok(n @ 1..=10) => app.workspace = Some(n - 1),
                        _ => errors.push(value.problem(WORKSPACE)),
                    },
                    "floating" => match value.text {
                        "yes" => app.floating = true,
                        "no" => {}
                        _ => errors.push(value.unknown("a floating setting", &["yes", "no"])),
                    },
                    "silent" => match value.text {
                        "yes" => app.silent = true,
                        "no" => {}
                        _ => errors.push(value.unknown("a silent setting", &["yes", "no"])),
                    },
                    _ => {}
                }
            }
            c.apps.push(app);
            return;
        }
        if self.kind == "gaps" {
            c.gaps = self.gaps;
        }
        if self.kind == "wallpaper" {
            c.wallpaper = super::wallpaper::parse(self, errors);
            return;
        }
        if self.kind != "layout" {
            return;
        }
        let Some(weights) = self.fields.get("columns") else {
            if !self.suggested_columns {
                errors.push(self.label.problem(MISSING_COLUMNS));
            }
            for name in ["fill", "extra"] {
                if let Some(value) = self.fields.get(name) {
                    for item in value.text.split(',') {
                        let word = value.part(item.trim());
                        if !["left", "middle", "right"].contains(&word.text)
                            && column_index(word.text, usize::MAX).is_none()
                        {
                            let mut d = word.unknown(COLUMN, &["left", "middle", "right"]);
                            d.expected =
                                "left, middle, right, or a column number such as 1 or 1st".into();
                            errors.push(d);
                        }
                    }
                }
            }
            return;
        };
        let mut widths = Vec::new();
        for w in weights.text.split_whitespace() {
            match w.strip_suffix('%').unwrap_or(w).parse::<f64>() {
                Ok(n) if n > 0.0 && n.is_finite() => widths.push(n),
                _ => errors.push(weights.part(w).width_error()),
            }
        }
        let count = weights.text.split_whitespace().count();
        let mut column = |w: Word| {
            let found = column_index(w.text, count);
            if found.is_none() {
                let names = column_names(count);
                let mut d = w.unknown(
                    COLUMN,
                    &names.iter().map(String::as_str).collect::<Vec<_>>(),
                );
                if w.text == "middle" {
                    d.message = MIDDLE.into();
                }
                errors.push(d);
            }
            found
        };
        let order: Vec<_> = match self.fields.get("fill") {
            Some(v) => v
                .text
                .split(',')
                .filter_map(|s| column(v.part(s.trim())))
                .collect(),
            None => (0..count).collect(),
        };
        let extra = self
            .fields
            .get("extra")
            .and_then(|v| column(*v))
            .or(order.last().copied());
        let keep = self.fields.get("empty").is_some_and(|v| match v.text {
            "collapse" => false,
            "keep" => true,
            _ => {
                errors.push(v.unknown(EMPTY, &["keep", "collapse"]));
                false
            }
        });
        if let Some(extra) = extra
            && widths.len() == count
            && !order.is_empty()
        {
            let mut layout = Layout::new(self.label.text.into(), widths, order, extra, keep);
            layout.gaps = self.gaps;
            c.layouts.push(layout);
        }
    }
    pub(super) fn entry(
        &mut self,
        key: Word<'_>,
        value: Word<'_>,
        c: &mut Config,
        modifier: u32,
        errors: &mut Vec<Diagnostic>,
    ) {
        self.entries += 1;
        match self.kind {
            "gaps" => {
                let setting = match key.text {
                    "inner" => &mut self.gaps.inner,
                    "outer" => &mut self.gaps.outer,
                    _ => {
                        errors.push(key.unknown(SETTING, &["inner", "outer"]));
                        return;
                    }
                };
                if value.text.bytes().all(|b| b.is_ascii_digit()) {
                    *setting = Some(value.text.parse().unwrap_or(i32::MAX));
                } else {
                    errors.push(value.error(
                        "Enter a non-negative whole number of pixels.",
                        "0 or more pixels",
                    ));
                }
            }
            "wallpaper" => super::wallpaper::setting(key, errors),
            "keybinds" => {
                let k = combo(key, modifier);
                // All actions take at most two words. Retain the third for diagnostics.
                let mut storage = [""; 3];
                let mut len = 0;
                for (i, w) in value.text.split_whitespace().take(3).enumerate() {
                    storage[i] = w;
                    len = i + 1
                }
                let words = &storage[..len];
                let a = if words == ["none"] {
                    Ok(None)
                } else {
                    action(words).map(Some).ok_or_else(|| {
                        let op = words[0];
                        if !ACTIONS.contains(&op) {
                            return value.part(op).unknown(ACTION, ACTIONS);
                        }
                        let takes_arg =
                            matches!(op, "focus" | "move" | "layout" | "workspace" | "send");
                        let length = 1 + usize::from(takes_arg);
                        if let Some(extra) = words.get(length) {
                            return value
                                .part(extra)
                                .error(EXTRA_ARGS, words[..length].join(" "));
                        }
                        let arg = value.part(words.get(1).copied().unwrap_or(op));
                        match op {
                            "focus" | "move" => {
                                arg.unknown(DIRECTION, &["left", "right", "up", "down"])
                            }
                            "layout" => arg.unknown(CYCLE, &["next", "prev"]),
                            "workspace" | "send" => arg.problem(WORKSPACE),
                            _ => arg.error(NO_ARGS, op),
                        }
                    })
                };
                let k = k.map_err(|d| errors.push(d)).ok();
                if let Some(k) = k
                    && !self.seen_keys.insert(k)
                {
                    errors.push(key.problem(DUP_BIND));
                }
                match a {
                    Ok(a) => {
                        if let Some(k) = k
                            && crate::keymap::lookup(modifier, k.modifiers, k.key) != a
                        {
                            c.keys.overrides.insert(k, a);
                        }
                    }
                    Err(d) => errors.push(d),
                }
            }
            "window" if !WINDOW.contains(&key.text) => errors.push(key.unknown(SETTING, WINDOW)),
            "app" => {
                if !APP.contains(&key.text) {
                    errors.push(key.unknown(SETTING, APP));
                    return;
                }
                if !matches!(key.text, "global-keys" | "exclusive-keys") {
                    return;
                }
                for item in value.text.split(',') {
                    match combo(value.part(item.trim()), modifier) {
                        Ok(combo) => c.keys.pass.push(PassRule {
                            combo,
                            exclusive: key.text == "exclusive-keys",
                            pattern: self.label.text.into(),
                        }),
                        Err(d) => errors.push(d),
                    }
                }
            }
            _ => {}
        }
    }
}
