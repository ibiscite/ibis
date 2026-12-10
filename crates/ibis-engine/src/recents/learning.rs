//! Local ranking evidence from confirmed citations. The history has no query,
//! title, citation text or document name. App and document scopes are opaque.
use super::{SavedHistory, valid};
use ibis_core::{
    contract::{Fingerprint, ItemRef, Snapshot},
    destination::AppId,
    search::Affinities,
};
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

pub(super) const MAX_CITATIONS: usize = 192;
const MAX_ITEMS: usize = 30;
const DAY_MS: u64 = 86_400_000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Citation {
    items: Vec<ItemRef>,
    app: Option<Fingerprint>,
    document: Option<Fingerprint>,
    at_ms: u64,
}

impl Citation {
    pub(super) fn valid(&self) -> bool {
        !self.items.is_empty() && self.items.len() <= MAX_ITEMS && self.items.iter().all(|item| valid(&item.key))
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Context<'a> {
    pub app: Option<&'a AppId>,
    pub document: Option<&'a str>,
    pub shelf: &'a [ItemRef],
}

fn app_id(app: &AppId) -> Fingerprint {
    Fingerprint::of_bytes(app.normalized().as_bytes())
}

fn document_id(document: &str) -> Option<Fingerprint> {
    (document.len() == 64 && document.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| Fingerprint::of_bytes(document.as_bytes()))
}

pub(super) fn enabled(path: &Path) -> bool {
    crate::settings::load(path)
        .cites()
        .is_ok_and(|settings| settings.portable.learn_search())
}

pub(crate) fn record(settings: &Path, context: Context<'_>, items: &[ItemRef]) -> io::Result<()> {
    if items.is_empty() || !enabled(settings) {
        return Ok(());
    }
    let path = settings.with_file_name("recents.json");
    let _writer = crate::settings::writer_lock(settings).map_err(io::Error::other)?;
    if !enabled(settings) {
        return Ok(());
    }
    let mut items = items
        .iter()
        .filter(|item| valid(&item.key))
        .take(MAX_ITEMS)
        .cloned()
        .collect::<Vec<_>>();
    items.sort_unstable();
    items.dedup();
    let update = Citation {
        items,
        app: context.app.map(app_id),
        document: context.document.and_then(document_id),
        at_ms: crate::service::now_ms(),
    };
    if update.valid() {
        let mut history = SavedHistory::open(&path);
        history.search.insert(0, update);
        history.search.truncate(MAX_CITATIONS);
        history.save(&path)?;
    }
    Ok(())
}

pub(crate) fn clear(settings: &Path) -> io::Result<()> {
    let path = settings.with_file_name("recents.json");
    let _writer = crate::settings::writer_lock(settings).map_err(io::Error::other)?;
    if let Some(mut history) = SavedHistory::read(&path)
        && !history.search.is_empty()
    {
        history.search.clear();
        history.save(&path)?;
    }
    Ok(())
}

/// How long a read in Zotero's reader still counts, in days.
const READ_DAYS: u64 = 30;

/// Add items Zotero's reader showed lately (`read` as seconds since 1970),
/// strongest today and fading over [`READ_DAYS`]: a paper just read is
/// likely the one about to be cited. Nothing is kept; Zotero holds the times.
pub(crate) fn add_reading(scores: &mut Option<Affinities>, read: impl Iterator<Item = (ItemRef, i64)>, now_secs: u64) {
    for (item, time) in read {
        let Ok(time) = u64::try_from(time) else { continue };
        // A time ahead of this clock counts as today.
        let days = now_secs.saturating_sub(time) / (DAY_MS / 1000);
        if days >= READ_DAYS {
            continue;
        }
        *scores.get_or_insert_default().entry(item).or_default() += 32 / (days as u32 + 1);
    }
}

pub(crate) fn affinities(
    settings: &Path,
    context: Context<'_>,
    snapshot: &Snapshot,
    cited: &[String],
) -> Option<Affinities> {
    let path = settings.with_file_name("recents.json");
    if (!path.is_file() && cited.is_empty()) || !enabled(settings) {
        return None;
    }
    let mut scores = Affinities::new();
    let now = crate::service::now_ms();
    let app = context.app.map(app_id);
    let document = context.document.and_then(document_id);
    for citation in SavedHistory::open(&path).search {
        let weeks = now.saturating_sub(citation.at_ms) / (14 * DAY_MS);
        let recent = 32 / (weeks.min(31) as u32 + 1);
        let same_app = app.is_some() && app == citation.app;
        let cited_here = document.is_some() && document == citation.document && same_app;
        let together = context.shelf.iter().any(|item| citation.items.contains(item));
        for item in citation.items {
            let context_weight =
                1 + 2 * u32::from(same_app) + 3 * u32::from(together && !context.shelf.contains(&item));
            *scores.entry(item).or_default() += recent * context_weight + 64 * u32::from(cited_here);
        }
    }
    for reference in cited {
        if let Some(id) = snapshot.resolve_opaque(reference) {
            *scores.entry(id.clone()).or_default() += 128;
        }
    }
    Some(scores)
}
