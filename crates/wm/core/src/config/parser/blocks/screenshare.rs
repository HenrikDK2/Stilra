//! Exclude blocks nested in `screenshare`: one match rule or a preset, and the hiding mode.

use super::super::super::screenshare::{ExcludeMatch, ExcludeMode, ExcludeRule, PRESETS, preset};

use super::*;

/// Keys that choose what an exclude rule matches.
const MATCH_KEYS: [&str; 3] = ["app-id", "title", "layer"];

impl Block<'_> {
    /// Validates a closed exclude block and appends its rules to `config.screenshare`.
    pub(super) fn finish_exclude(self, config: &mut Config, errors: &mut Vec<Diagnostic>) {
        let mode = self.exclude_mode(errors);
        let mut match_words: Vec<(&str, Word<'_>)> = MATCH_KEYS
            .iter()
            .filter_map(|&key| Some((key, *self.fields.get(key)?)))
            .collect();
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

        if value.text.trim_matches('*').contains('*') {
            errors.push(value.problem(MATCH_WILDCARD));
        }

        if mode == Some(ExcludeMode::Blur) && key != "app-id" {
            errors.push(self.fields["mode"].problem(BLUR_APP_ID));
        }

        let matcher = match key {
            "app-id" => ExcludeMatch::AppId(value.text.into()),
            "title" => ExcludeMatch::Title(value.text.into()),
            _ => ExcludeMatch::Layer(value.text.into()),
        };

        config.screenshare.exclude.push(ExcludeRule {
            matcher,
            mode: mode.unwrap_or_default(),
            name: value.text.into(),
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
