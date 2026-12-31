//! The short lists the Library shows of itself: what was cited, by document,
//! what an AI app added that nobody has looked at yet, and the library's own
//! kinds of reference, collections and tags.

use super::*;
use crate::recents::{self, RecentGroup};
use crate::write::Proposals;
use ibis_core::contract::{Collection, Fingerprint};

/// What the connection knows beside the open library.
pub(crate) struct Beside<'a> {
    pub settings: &'a Path,
    /// What was cited since Ibis opened, newest document first.
    pub opening: Vec<RecentGroup>,
}

impl List {
    pub fn is_cited(&self) -> bool {
        use HomeLibraryListId::{Cited, CitedIn, CitedSinceOpening};
        matches!(self.row.id, Cited {} | CitedSinceOpening {} | CitedIn { .. })
    }

    pub fn is_added_by_ai(&self) -> bool {
        self.row.id == HomeLibraryListId::AddedByAi {}
    }
}

#[derive(Clone)]
pub(super) struct List {
    pub row: HomeLibraryList,
    pub items: Arc<[ItemRef]>,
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
        .filter(|item| snapshot.get(item).and_then(|row| row.object.as_record()).is_some() && seen.insert(*item))
        .cloned()
        .collect()
}

/// Bound each group separately. Search finds the rest by `in:` and `#`.
const MENU_LIMIT: usize = 60;

/// A lone kind is useful only if it was already selected before a refresh.
pub(super) fn visible<'a>(lists: &'a [List], active: Option<&'a HomeLibraryListId>) -> impl Iterator<Item = &'a List> {
    let kind = |list: &List| matches!(list.row.id, HomeLibraryListId::Kind { .. });
    let several = lists.iter().filter(|list| kind(list)).nth(1).is_some();
    lists
        .iter()
        .filter(move |list| several || !kind(list) || active == Some(&list.row.id))
}

/// Kinds, collections and tags change only when the library is read again.
pub(super) fn own(snapshot: &Snapshot, words: Words) -> Vec<List> {
    let mut kinds: BTreeMap<&str, Vec<ItemRef>> = BTreeMap::new();
    let mut collections = Vec::new();
    let mut tags = BTreeMap::<String, (String, Vec<ItemRef>)>::new();
    let mut add_tag = |name: &str, items: &[ItemRef]| {
        let name = name.trim();
        if !name.is_empty() {
            tags.entry(name.to_lowercase())
                .or_insert_with(|| (name.to_owned(), Vec::new()))
                .1
                .extend_from_slice(items);
        }
    };
    for row in snapshot.objects() {
        match &row.object {
            LibraryObject::Record(record) => {
                kinds.entry(field(record, "type")).or_default().push(record.id.clone());
                for name in field(record, "keyword").split([',', ';']) {
                    add_tag(name, std::slice::from_ref(&record.id));
                }
            }
            LibraryObject::Tag(tag) => add_tag(&tag.name, &tag.items),
            LibraryObject::Collection(collection) => {
                let parent = |of: &Collection| match &snapshot.get(of.parent.as_ref()?)?.object {
                    LibraryObject::Collection(parent) => Some(parent),
                    _ => None,
                };
                let mut way: Vec<_> = std::iter::successors(Some(collection), |of| parent(of))
                    .take(32)
                    .map(|of| of.name.trim())
                    .collect();
                way.reverse();
                collections.push((way.join(" / "), collection));
            }
            _ => {}
        }
    }
    kinds.remove("");
    let mut kinds: Vec<_> = kinds
        .into_iter()
        .map(|(kind, items)| (fields::type_label(words, kind), kind, items))
        .collect();
    kinds.sort();
    collections.sort_by_cached_key(|(name, collection)| (ibis_core::search::normalize(name), collection.id.clone()));
    collections.truncate(MENU_LIMIT);
    let list = |id, title, items: Vec<ItemRef>| List {
        row: HomeLibraryList {
            id,
            title,
            app: None,
            count: items.len(),
        },
        items: items.into(),
        empty: words.get("home-local-no-matches"),
    };
    let kinds = kinds.into_iter().map(|(title, kind, items)| {
        let kind = kind.to_owned();
        list(HomeLibraryListId::Kind { kind }, title, items)
    });
    let collections = collections.into_iter().map(|(title, collection)| {
        let item = collection.id.clone();
        let items = once(collection.items.iter(), snapshot);
        list(HomeLibraryListId::Collection { item }, title, items)
    });
    let tags = tags
        .into_iter()
        .filter_map(|(name, (label, items))| {
            let items = once(items.iter(), snapshot);
            (!items.is_empty()).then(|| list(HomeLibraryListId::Tag { name }, format!("#{label}"), items))
        })
        .take(MENU_LIMIT);
    kinds.chain(collections).chain(tags).collect()
}

pub(super) fn read(beside: Beside<'_>, snapshot: &Snapshot, words: Words, on: bool) -> Lists {
    let history = recents::List::beside(beside.settings, on);
    let empty = words.get(if on { "home-no-citations" } else { "home-history-off" });
    let list = |id: HomeLibraryListId, title: String, app: Option<String>, items: Vec<ItemRef>| List {
        row: HomeLibraryList {
            id,
            title,
            app,
            count: items.len(),
        },
        items: items.into(),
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
    // Each proposal has its own review row, even before a reference exists.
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

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::Language;
    use serde_json::json;

    #[test]
    fn a_collection_is_named_by_its_place_and_holds_only_its_references() {
        let item = |key: &str| ItemRef {
            library: LibraryId::new("Mine").unwrap(),
            key: key.into(),
        };
        let collection = |key: &str, name: &str, parent: Option<&str>, items: &[&str]| {
            LibraryObject::Collection(Collection {
                id: item(key),
                name: name.into(),
                parent: parent.map(item),
                items: items.iter().map(|key| item(key)).collect(),
            })
        };
        let paper = json!({"id": item("A"), "csl": {"type": "book", "title": "Invented tides"}});
        let snapshot = Snapshot::new(vec![
            LibraryObject::Record(serde_json::from_value(paper).unwrap()),
            LibraryObject::Tag(ibis_core::contract::Tag {
                id: item("tag"),
                name: "Reading".into(),
                items: vec![item("A"), item("gone"), item("A")],
            }),
            collection("thesis", "Thesis", None, &["A"]),
            // One reference has left the library, and one is listed twice.
            collection("reading", "Reading", Some("thesis"), &["A", "gone", "A", "tag"]),
            // Two that hold each other end somewhere.
            collection("round", "Round", Some("about"), &[]),
            collection("about", "About", Some("round"), &[]),
        ])
        .unwrap();
        let own = own(&snapshot, Words(Language::English));
        let lists: Vec<_> = visible(&own, None).collect();
        let named: Vec<_> = lists
            .iter()
            .map(|list| (list.row.title.as_str(), list.row.count))
            .collect();
        assert!(named.contains(&("Thesis", 1)) && named.contains(&("Thesis / Reading", 1)));
        assert!(named.contains(&("#Reading", 1)));
        assert_eq!(lists.len(), 5);
        assert!(lists.iter().all(|list| !list.is_cited() && !list.is_added_by_ai()));
    }
}
