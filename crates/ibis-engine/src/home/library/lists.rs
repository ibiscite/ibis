//! The short lists the Library shows of itself: what was cited, by document,
//! and what an AI app added that nobody has looked at yet.

use super::*;
use crate::recents::{self, RecentGroup};
use crate::write::Proposals;
use ibis_core::contract::Fingerprint;

/// What the connection knows beside the open library.
pub(crate) struct Beside<'a> {
    pub settings: &'a Path,
    /// What was cited since Ibis opened, newest document first.
    pub opening: Vec<RecentGroup>,
}

impl List {
    pub fn is_cited(&self) -> bool {
        self.row.id != HomeLibraryListId::AddedByAi {}
    }
}

pub(super) struct List {
    pub row: HomeLibraryList,
    pub items: Vec<ItemRef>,
    /// What the page says when the list holds nothing.
    pub empty: String,
}

pub(super) struct Lists {
    pub all: Vec<List>,
    pub to_review: BTreeMap<ItemRef, HomeLibraryReview>,
    /// The ones Ibis could check, by their name in the journal.
    pub verified: Vec<String>,
    /// How many of them are not in this library.
    pub elsewhere: usize,
}

/// Each reference once, where it comes first.
fn once<'a>(items: impl Iterator<Item = &'a ItemRef>, snapshot: &Snapshot) -> Vec<ItemRef> {
    let mut seen = BTreeSet::new();
    items
        .filter(|item| snapshot.get(item).is_some() && seen.insert(*item))
        .cloned()
        .collect()
}

pub(super) fn read(beside: Beside<'_>, snapshot: &Snapshot, words: Words) -> Lists {
    let on = crate::settings::load(beside.settings)
        .cites()
        .is_ok_and(|saved| saved.portable.recent_citations());
    let history = recents::List::open(beside.settings.with_file_name("recents.json"), on);
    let empty = words.get(if on { "home-no-citations" } else { "home-history-off" });
    let list = |id: HomeLibraryListId, title: String, app: Option<String>, items: Vec<ItemRef>| List {
        row: HomeLibraryList {
            id,
            title,
            app,
            count: items.len(),
        },
        items,
        empty: empty.clone(),
    };
    let of = |groups: &[RecentGroup]| once(groups.iter().flat_map(|group| &group.items), snapshot);
    let mut all = vec![list(
        HomeLibraryListId::Cited {},
        words.get("home-cited"),
        None,
        of(history.groups()),
    )];
    if on {
        let opening = of(&beside.opening);
        all.push(list(
            HomeLibraryListId::CitedSinceOpening {},
            words.get("home-cited-since-opening"),
            None,
            opening,
        ));
        let grants = crate::grants::Grants::beside(beside.settings);
        for group in history.groups() {
            let items = once(group.items.iter(), snapshot);
            if items.is_empty() {
                continue;
            }
            let app = grants.app_name(&ibis_core::destination::AppId {
                system: crate::SYSTEM,
                id: group.app.clone(),
            });
            let (place, title) = match &group.document {
                None => ("", app),
                Some(document) => (
                    document.identity.as_str(),
                    words.with("home-cited-group", &[("document", &document.name), ("app", &app)]),
                ),
            };
            let place = Fingerprint::of_bytes(format!("{}\0{place}", group.app).as_bytes());
            all.push(list(
                HomeLibraryListId::CitedIn { place },
                title,
                Some(group.app.clone()),
                items,
            ));
        }
    }
    let proposals = Proposals::beside(beside.settings);
    let waiting = proposals.to_review(words.0);
    let mut elsewhere = 0;
    let mut at: BTreeMap<(&LibraryId, &str), &ItemRef> = BTreeMap::new();
    if !waiting.is_empty() {
        for record in snapshot.objects().iter().filter_map(|row| row.object.as_record()) {
            let library = &record.id.library;
            at.insert((library, &record.id.key), &record.id);
            if let Ok(Some(key)) = record.citation_key() {
                at.entry((library, key)).or_insert(&record.id);
            }
        }
    }
    let mut to_review = BTreeMap::new();
    let mut added = Vec::new();
    let mut verified = Vec::new();
    for one in &waiting {
        let Some(&item) = at.get(&(&one.library, one.key.as_str())) else {
            elsewhere += 1;
            continue;
        };
        // A key can be used again. Show only the newest addition.
        if let std::collections::btree_map::Entry::Vacant(row) = to_review.entry(item.clone()) {
            row.insert(HomeLibraryReview {
                id: one.proposal.clone(),
                detail: one.detail.clone(),
            });
            added.push(item.clone());
            verified.extend(one.verified.then(|| one.proposal.clone()));
        }
    }
    let mut ai = list(
        HomeLibraryListId::AddedByAi {},
        words.get("home-added-by-ai"),
        None,
        added,
    );
    // What still waits for a yes is in no library, and so in no row.
    let waiting = proposals.to_confirm();
    ai.row.count += waiting;
    ai.empty = match waiting {
        0 => words.get("ai-add-reviewed"),
        count => words.counted("ai-add-to-confirm", &[("count", count)]),
    };
    all.push(ai);
    Lists {
        all,
        to_review,
        verified,
        elsewhere,
    }
}
