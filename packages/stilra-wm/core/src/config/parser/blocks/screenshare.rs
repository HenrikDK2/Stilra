//! The `screenshare` block's settings, and its nested exclude blocks: one match rule or a
//! preset, and the hiding mode.

use super::super::super::screenshare::{
    ExcludeMatch, ExcludeMode, ExcludeRule, PRESETS, Remember, ResizeMode, ShareSettings,
    StreamSize, preset,
};

use super::*;

/// Frame rates `max-fps` accepts besides `auto`.
const MAX_FPS: std::ops::RangeInclusive<u32> = 15..=240;

/// Keys that choose what an exclude rule matches.
const MATCH_KEYS: [&str; 3] = ["app-id", "title", "layer"];

impl Block<'_> {
    /// Validates one `screenshare` setting and stores it in `config.screenshare`.
    pub(super) fn screenshare_entry(
        &self,
        key: Word<'_>,
        value: Word<'_>,
        config: &mut Config,
        errors: &mut Vec<Diagnostic>,
    ) {
        let settings = &mut config.screenshare.settings;

        match key.text {
            "direct" if value.text == "@default" => {}
            "direct" => config.screenshare.direct = super::app::direct(value, errors),
            "max-fps" => settings.max_fps = max_fps(value, settings, errors),
            "resize" => {
                settings.resize = choice(
                    value,
                    &[("fit", ResizeMode::Fit), ("resize", ResizeMode::Resize)],
                    settings.resize,
                    errors,
                );
            }
            "stream-size" => {
                settings.stream_size = choice(
                    value,
                    &[
                        ("auto", StreamSize::Auto),
                        ("native", StreamSize::Native),
                        ("half", StreamSize::Half),
                        ("1080p", StreamSize::Fhd),
                    ],
                    settings.stream_size,
                    errors,
                );
            }
            "border" => settings.border = yes_no(value, settings.border, errors),
            "hide-notifications" => {
                settings.hide_notifications = yes_no(value, settings.hide_notifications, errors);
            }
            "remember" => {
                settings.remember = choice(
                    value,
                    &[("ask", Remember::Ask), ("never", Remember::Never)],
                    settings.remember,
                    errors,
                );
            }
            "keepalive" => settings.keepalive_ms = keepalive(value, settings, errors),
            // Unknown settings are ignored: a newer config keeps working.
            _ => {}
        }
    }

    /// Validates a closed exclude block and appends its rules to `config.screenshare`.
    pub(super) fn finish_exclude(self, config: &mut Config, errors: &mut Vec<Diagnostic>) {
        let mode = self.exclude_mode(errors);
        let mut match_words: Vec<(&str, Word<'_>)> = MATCH_KEYS
            .iter()
            .filter_map(|&key| Some((key, *self.fields.get(key)?)))
            .collect();
        // perf-ok: stable order matters (words on one line keep source order)
        match_words.sort_by_key(|(_, value)| value.line.number);

        if self.named {
            self.finish_preset(&match_words, mode, config, errors);
            return;
        }

        let Some(&(key, value)) = match_words.first() else {
            errors.push(self.label.problem(EXCLUDE_MATCH));
            return;
        };

        for &(_, extra) in &match_words[1..] {
            errors.push(extra.problem(EXCLUDE_TWO_MATCHES));
        }

        let pattern = unquote(value.text);

        if pattern.trim_matches('*').contains('*') {
            errors.push(value.problem(MATCH_WILDCARD));
        }

        if mode == Some(ExcludeMode::Blur) && key != "app-id" {
            errors.push(self.fields["mode"].problem(BLUR_APP_ID));
        }

        let matcher = match key {
            "app-id" => ExcludeMatch::AppId(pattern.clone()),
            "title" => ExcludeMatch::Title(pattern.clone()),
            _ => ExcludeMatch::Layer(pattern.clone()),
        };

        config.screenshare.exclude.push(ExcludeRule {
            matcher,
            mode: mode.unwrap_or_default(),
            name: pattern,
        });
    }

    /// Expands `exclude <preset> { }`; presets take no match key and only mask mode.
    fn finish_preset(
        &self,
        match_words: &[(&str, Word<'_>)],
        mode: Option<ExcludeMode>,
        config: &mut Config,
        errors: &mut Vec<Diagnostic>,
    ) {
        for &(_, value) in match_words {
            errors.push(value.problem(PRESET_MATCH));
        }

        if mode == Some(ExcludeMode::Blur) {
            errors.push(self.fields["mode"].problem(BLUR_APP_ID));
        }

        match preset(self.label.text) {
            Some(rules) => config.screenshare.exclude.extend(rules),
            None => errors.push(self.label.unknown(PRESET, PRESETS)),
        }
    }

    /// Reads `mode`; `None` when absent or invalid, after reporting an invalid value.
    fn exclude_mode(&self, errors: &mut Vec<Diagnostic>) -> Option<ExcludeMode> {
        let value = self.fields.get("mode")?;

        match value.text {
            "mask" => Some(ExcludeMode::Mask),
            "blur" => Some(ExcludeMode::Blur),
            _ => {
                errors.push(value.problem(EXCLUDE_MODE));
                None
            }
        }
    }
}

/// Removes the double quotes around a match value; `\"` and `\\` stand for a quote and a backslash.
/// Quotes let a value hold a `#` that would otherwise start a comment.
fn unquote(text: &str) -> String {
    let mut result = String::new();
    let mut chars = text.chars().peekable();

    while let Some(character) = chars.next() {
        match character {
            '"' => {}
            '\\' if matches!(chars.peek(), Some('"' | '\\')) => {
                result.extend(chars.next());
            }
            other => result.push(other),
        }
    }

    result
}

/// Reads one of `options`; anything else is reported and `current` kept.
fn choice<T: Copy>(
    value: Word<'_>,
    options: &[(&str, T)],
    current: T,
    errors: &mut Vec<Diagnostic>,
) -> T {
    match options.iter().find(|(name, _)| *name == value.text) {
        Some(&(_, chosen)) => chosen,
        None => {
            let names: Vec<&str> = options.iter().map(|(name, _)| *name).collect();
            errors.push(value.unknown("a choice here", &names));
            current
        }
    }
}

/// Reads `yes` or `no`; anything else is reported and `current` kept.
fn yes_no(value: Word<'_>, current: bool, errors: &mut Vec<Diagnostic>) -> bool {
    choice(value, &[("yes", true), ("no", false)], current, errors)
}

/// Reads `auto` (0) or a frame rate from 15 to 240.
fn max_fps(value: Word<'_>, settings: &ShareSettings, errors: &mut Vec<Diagnostic>) -> u32 {
    if value.text == "auto" {
        return 0;
    }

    match value.text.parse::<u32>() {
        Ok(fps) if MAX_FPS.contains(&fps) => fps,
        _ => {
            errors.push(value.error("Enter auto or a frame rate.", "auto or 15 to 240"));
            settings.max_fps
        }
    }
}

/// Reads `off` (0) or a duration in milliseconds; durations beyond `u32` milliseconds saturate.
fn keepalive(value: Word<'_>, settings: &ShareSettings, errors: &mut Vec<Diagnostic>) -> u32 {
    if value.text == "off" {
        return 0;
    }

    match value.duration(&DurationRule::new(Units::SHORT).label("keepalive")) {
        Ok(keepalive) => u32::try_from(keepalive.as_millis()).unwrap_or(u32::MAX),
        Err(mut problem) => {
            problem.message = "Enter off or a duration with its unit.".into();
            problem.expected = "off or a number with a unit: ms, s or m".into();
            errors.push(problem);
            settings.keepalive_ms
        }
    }
}
