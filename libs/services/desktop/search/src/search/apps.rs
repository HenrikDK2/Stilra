//! Shared application matching and ranking for Seek and Files' Open With chooser.

use std::{cmp::Reverse, sync::Arc};

use crate::{
    DesktopEntry,
    path_search::{DesktopFields, Quality, Query, fold::fold as fold_for_search},
};

use super::usage::{Scores, Usage};

pub(super) struct SearchableApp {
    name: String,
    id: String,
    generic_name: Option<String>,
    keywords: Vec<String>,
    entry: DesktopEntry,
}

impl SearchableApp {
    fn from_entry(entry: DesktopEntry) -> Self {
        let name = fold_for_search(&entry.name);
        let id = fold_for_search(&entry.id);
        let generic_name = entry.generic_name().map(fold_for_search);
        let keywords = entry
            .keywords()
            .iter()
            .map(|kw| fold_for_search(kw))
            .collect();
        Self {
            name,
            id,
            generic_name,
            keywords,
            entry,
        }
    }

    fn fields(&self) -> DesktopFields<'_> {
        DesktopFields {
            name_folded: &self.name,
            name_original: &self.entry.name,
            id_folded: &self.id,
            generic_folded: self.generic_name.as_deref(),
            generic_original: self.entry.generic_name(),
            keywords_folded: &self.keywords,
        }
    }
}

pub(super) fn searchable(entries: Vec<DesktopEntry>) -> Vec<SearchableApp> {
    entries.into_iter().map(SearchableApp::from_entry).collect()
}

pub(super) fn app_matches(
    apps: &[SearchableApp],
    query: &Query,
    scores: &Scores,
    limit: usize,
) -> Arc<[DesktopEntry]> {
    if limit == 0 {
        return Arc::from([]);
    }

    let collect = || {
        apps.iter()
            .filter_map(|item| {
                let rank = query.app(&item.fields())?;
                let activity = Reverse(scores.get(Usage::App(&item.entry.id)));
                let key = (rank, activity, item.name.len(), &item.name, &item.id);
                Some((key, &item.entry))
            })
            .collect::<Vec<_>>()
    };
    let mut ranked = collect();
    if limit >= ranked.len() / 2 {
        ranked.sort_unstable_by_key(|item| item.0);
    } else if ranked.is_sorted_by(|a, b| a.0 > b.0) {
        ranked.reverse();
    } else if !ranked.is_sorted_by_key(|item| item.0) {
        let (prefix, pivot, _) = ranked.select_nth_unstable_by_key(limit, |item| item.0);
        prefix.sort_unstable_by_key(|item| item.0);
        // Equal folded keys can represent different commands. Restore the full
        // sort's tie order if any of the published entries are affected.
        if prefix.windows(2).any(|pair| pair[0].0 == pair[1].0) || prefix[limit - 1].0 == pivot.0 {
            ranked = collect();
            ranked.sort_unstable_by_key(|item| item.0);
        }
    }

    ranked
        .into_iter()
        .take(limit)
        .map(|(_, app)| app.clone())
        .collect()
}

/// Rank indices of `apps` matching `query` using Seek's shared application matcher.
/// Empty or whitespace-only queries keep all indices in their original order.
pub fn rank_apps(apps: &[DesktopEntry], query: &str) -> Vec<usize> {
    let compiled = Query::new(query);
    if compiled.is_empty() && !compiled.has_parent() {
        return (0..apps.len()).collect();
    }

    let mut ranked: Vec<(Quality, usize, String, String, usize)> = apps
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            let folded_name = fold_for_search(&entry.name);
            let folded_id = fold_for_search(&entry.id);
            let folded_generic = entry.generic_name().map(fold_for_search);
            let folded_keywords: Vec<String> = entry
                .keywords()
                .iter()
                .map(|kw| fold_for_search(kw))
                .collect();
            let fields = DesktopFields {
                name_folded: &folded_name,
                name_original: &entry.name,
                id_folded: &folded_id,
                generic_folded: folded_generic.as_deref(),
                generic_original: entry.generic_name(),
                keywords_folded: &folded_keywords,
            };
            let quality = compiled.app(&fields)?;
            let name_len = folded_name.len();
            Some((quality, name_len, folded_name, folded_id, index))
        })
        .collect();
    ranked.sort_unstable();
    ranked
        .into_iter()
        .map(|(_, _, _, _, index)| index)
        .collect()
}

#[cfg(test)]
mod tests;
