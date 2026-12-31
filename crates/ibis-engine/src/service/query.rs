use super::{CollectionMatch, EngineError, State, library_name};
use crate::request::{SearchRequest, ZoteroLibrary};
use crate::{Cancellation, Engine};
use ibis_core::{
    contract::{Collection, ErrorCode, ItemRef, LibraryId, LibraryObject},
    search::{
        MatchField, PastedList, RecordHit, SearchOptions, SearchScope, normalize,
        query::{FieldKind, Filter, Holding, ParsedQuery, QueryExplanation},
    },
};
use ibis_os::sync::MutexExt;
use ibis_sources::zotero_source::ChildKind;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

impl Engine {
    /// Complete the last scope token against the same snapshot the search uses.
    pub(crate) fn picker_scopes(&self, query: &str) -> Option<Vec<(String, String)>> {
        let token = ibis_core::search::query::split(query, |c| c == ';' || c.is_whitespace()).last()?;
        let head = query.strip_suffix(token)?;
        let (prefix, partial) = ["in:", "#", "lib:"]
            .into_iter()
            .find_map(|prefix| token.strip_prefix(prefix).map(|part| (prefix, part)))?;
        if partial.ends_with(['"', '”']) && partial.chars().skip(1).any(|c| matches!(c, '"' | '”')) {
            return None;
        }
        let needle = normalize(partial.trim_start_matches(['"', '“']));
        let state = self.state().ok()?;
        // Two places can have one name; each is its own choice. A tag is one everywhere.
        let mut choices = BTreeSet::new();
        let mut add = |label: &str, value: &str| {
            if !label.is_empty() && !value.contains(['"', '“', '”']) && normalize(label).starts_with(&needle) {
                choices.insert((label.to_owned(), value.to_owned()));
            }
        };
        if prefix == "lib:" {
            let sources = self.shared.sources.recover_lock();
            for info in state.libraries.values() {
                let name = library_name(info, sources.file_path(&info.id).as_deref());
                add(&name, info.id.as_str());
            }
        } else {
            for item in state.index.snapshot().objects() {
                match (&item.object, prefix) {
                    (LibraryObject::Collection(collection), "in:") => {
                        add(collection.name.trim(), &qualified_id(&collection.id));
                    }
                    (LibraryObject::Tag(tag), "#") => add(&tag.name, &tag.name),
                    (LibraryObject::Record(record), "#") => {
                        if let Some(keywords) = record.csl.get("keyword").and_then(serde_json::Value::as_str) {
                            for word in keywords.split([',', ';']) {
                                add(word.trim(), word.trim());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let choices: Vec<_> = choices.into_iter().collect();
        let alike = choices.chunk_by(|(one, _), (other, _)| one == other);
        let shown = alike.flat_map(|alike| {
            let alike = &alike[..alike.len().min(5)];
            let places = |whole| -> Vec<_> {
                let place = |(_, value): &(String, String)| self.scope_place(&state, prefix, value, whole);
                alike.iter().map(place).collect()
            };
            // Even a name with just one row can be another collection's key.
            let readable = match alike {
                [(name, id)] if prefix == "in:" => unambiguous_name(&state, name, id),
                _ => None,
            };
            let mut near = match alike {
                [_] if prefix != "in:" || readable.is_some() => vec![None],
                _ => places(false),
            };
            if near.iter().collect::<HashSet<_>>().len() < alike.len() {
                near = places(true);
            }
            // Two libraries may themselves have the same display name.
            if prefix == "in:" && near.iter().collect::<HashSet<_>>().len() < alike.len() {
                for (place, (_, id)) in near.iter_mut().zip(alike) {
                    *place = Some(
                        place
                            .as_ref()
                            .map_or_else(|| id.clone(), |path| format!("{path} / {id}")),
                    );
                }
            }
            alike.iter().zip(near).map(|((name, value), place)| {
                // A collection may be renamed or gain a namesake before
                // this search is restored. Keep its id behind the chip.
                let clear = match prefix {
                    "in:" => false,
                    "lib:" => self.libraries_named(&state, name).len() == 1,
                    _ => true,
                };
                let value = if clear && !name.contains(['"', '“', '”']) {
                    name
                } else {
                    value
                };
                (
                    place.map_or_else(|| name.clone(), |place| format!("{name} ({place})")),
                    format!("{head}{prefix}\"{value}\" "),
                )
            })
        });
        let shown: Vec<_> = shown.take(5).collect();
        (!shown.is_empty()).then_some(shown)
    }

    /// Where one of several places with the same name is: the collection around it or
    /// its library, and a file's folder. The whole way there when that is alike too.
    fn scope_place(&self, state: &State, prefix: &str, value: &str, whole: bool) -> Option<String> {
        if prefix == "lib:" {
            let path = self
                .shared
                .sources
                .recover_lock()
                .file_path(&LibraryId::new(value).ok()?)?;
            let folder = path.parent()?;
            return Some(if whole {
                folder.display().to_string()
            } else {
                folder.file_name()?.to_string_lossy().into_owned()
            });
        }
        self.collection_place(state, collections(state, value, None).first()?, whole)
    }

    fn collection_place(&self, state: &State, collection: &Collection, whole: bool) -> Option<String> {
        let snapshot = state.index.snapshot();
        let around = |collection: &'_ Collection| match &snapshot.get(collection.parent.as_ref()?)?.object {
            LibraryObject::Collection(parent) => Some(parent),
            _ => None,
        };
        let mut way: Vec<_> = std::iter::successors(around(collection), |parent| around(parent))
            .take(if whole { 32 } else { 1 })
            .map(|parent| parent.name.clone())
            .collect();
        if whole || way.is_empty() {
            let library = &collection.id.library;
            let info = state.libraries.get(library)?;
            way.push(library_name(
                info,
                self.shared.sources.recover_lock().file_path(library).as_deref(),
            ));
        }
        way.reverse();
        Some(way.join(" / "))
    }
}

/// What a place in a filter is called.
#[derive(PartialEq, Eq)]
pub(crate) enum FilterName {
    Named(String),
    /// Several places have this name, or it is only a part of one.
    AsTyped,
    Unknown,
}

impl FilterName {
    fn of<'a>(mut names: impl Iterator<Item = &'a str>) -> Self {
        match (names.next(), names.next()) {
            (Some(name), None) => Self::Named(name.to_owned()),
            (Some(_), Some(_)) => Self::AsTyped,
            (None, _) => Self::Unknown,
        }
    }

    pub(crate) fn shown(self, typed: &str) -> String {
        match self {
            Self::Named(name) => name,
            Self::AsTyped | Self::Unknown => typed.to_owned(),
        }
    }
}

impl Engine {
    pub(crate) fn collection_name(&self, value: &str) -> FilterName {
        let Ok(state) = self.state() else {
            return FilterName::AsTyped;
        };
        let found = collections(&state, value, None);
        let [collection] = found.as_slice() else {
            return if found.is_empty() {
                FilterName::Unknown
            } else {
                FilterName::AsTyped
            };
        };
        let id = qualified_id(&collection.id);
        let qualify = id.eq_ignore_ascii_case(value) && unambiguous_name(&state, &collection.name, &id).is_none();
        FilterName::Named(self.collection_label(&state, collection, qualify))
    }

    fn collection_label(&self, state: &State, collection: &Collection, qualify: bool) -> String {
        let name = collection.name.trim();
        if qualify && let Some(place) = self.collection_place(state, collection, true) {
            return format!("{name} ({place})");
        }
        name.to_owned()
    }

    /// Resolve all visible matches together, keeping the first matching collection
    /// for each item and looking up its display name only once.
    pub(crate) fn found_collections<'a>(
        &self,
        hits: &'a [super::SearchHit],
        query: &QueryExplanation,
    ) -> BTreeMap<&'a ItemRef, String> {
        let mut wanted: HashSet<_> = hits
            .iter()
            .filter(|hit| hit.matched.contains(&MatchField::Collection))
            .map(|hit| hit.item.object.id())
            .collect();
        let mut found = BTreeMap::new();
        if wanted.is_empty() {
            return found;
        }
        let Ok(state) = self.state() else { return found };
        let words: Vec<_> = query
            .terms
            .iter()
            .filter(|term| !term.negated && matches!(term.field.as_deref(), None | Some("collection")))
            .map(|term| normalize(&term.value))
            .collect();
        // Count namesakes even when none of their papers made this page of results.
        let mut counts = HashMap::new();
        let mut visible = Vec::new();
        for row in state.index.snapshot().objects() {
            let LibraryObject::Collection(collection) = &row.object else {
                continue;
            };
            let name = normalize(&collection.name);
            if !words.iter().any(|word| name.contains(word)) {
                continue;
            }
            if !wanted.is_empty() {
                let rows: Vec<_> = collection.items.iter().filter_map(|item| wanted.take(item)).collect();
                if !rows.is_empty() {
                    visible.push((collection, name.clone(), rows));
                }
            }
            *counts.entry(name).or_insert(0usize) += 1;
        }
        for (collection, name, rows) in visible {
            let label = self.collection_label(&state, collection, counts[&name] > 1);
            found.extend(rows.into_iter().map(|id| (id, label.clone())));
        }
        found
    }

    pub(crate) fn library_filter_name(&self, value: &str) -> FilterName {
        let Ok(state) = self.state() else {
            return FilterName::AsTyped;
        };
        let named = self.libraries_named(&state, value);
        FilterName::of(named.iter().map(|(_, name)| name.as_str()))
    }

    /// The libraries `lib:` means, with their names.
    fn libraries_named<'a>(&self, state: &'a State, value: &str) -> Vec<(&'a LibraryId, String)> {
        let needle = normalize(value);
        let sources = self.shared.sources.recover_lock();
        state
            .libraries
            .values()
            .filter_map(|info| {
                let name = library_name(info, sources.file_path(&info.id).as_deref());
                let meant = info.id.as_str() == value
                    || !needle.is_empty()
                        && (normalize(&name).contains(&needle)
                            || info.zotero == Some(super::ZoteroLibrary::User) && "my library".contains(&needle));
                meant.then_some((&info.id, name))
            })
            .collect()
    }
}

fn qualified_id(id: &ItemRef) -> String {
    format!("{}/{}", id.library.as_str(), collection_key(id))
}

/// A quoted filter strips quotes and outer spaces. Only offer a name that
/// survives that reading and resolves to the very row the person picked.
fn unambiguous_name<'a>(state: &State, name: &'a str, qualified: &str) -> Option<&'a str> {
    let name = name.trim();
    if name.is_empty() || name.contains(['"', '“', '”']) || name.contains(char::is_control) {
        return None;
    }
    match collections(state, name, None).as_slice() {
        [found] if qualified_id(&found.id) == qualified => Some(name),
        _ => None,
    }
}

fn collections<'a>(state: &'a State, value: &str, libraries: Option<&[LibraryId]>) -> Vec<&'a Collection> {
    let value = value.trim();
    let snapshot = state.index.snapshot();
    let qualified = value
        .split_once('/')
        .filter(|(library, _)| LibraryId::new(library).is_ok_and(|id| state.libraries.contains_key(&id)));
    let name = normalize(value);
    let (mut names, mut keys) = (Vec::new(), Vec::new());
    for item in snapshot.objects() {
        if let LibraryObject::Collection(collection) = &item.object {
            let id = &collection.id;
            if libraries.is_some_and(|ids| !ids.contains(&id.library)) {
                continue;
            }
            let key = collection_key(id);
            if let Some((library, wanted)) = qualified {
                // A missing key in a known library must never turn into a name.
                if id.library.as_str() == library && key.eq_ignore_ascii_case(wanted) {
                    keys.push(collection);
                }
            } else if key.eq_ignore_ascii_case(value) {
                keys.push(collection);
            } else if normalize(&collection.name) == name {
                names.push(collection);
            }
        }
    }
    if keys.is_empty() { names } else { keys }
}

fn collection_key(id: &ItemRef) -> &str {
    id.key.strip_prefix("collection:").unwrap_or(&id.key)
}

fn child_kind(filter: &Filter) -> Option<ChildKind> {
    match filter {
        Filter::Has(Holding::Pdf) => Some(ChildKind::Pdf),
        Filter::Has(Holding::Notes) => Some(ChildKind::Note),
        _ => None,
    }
}

/// What the words of a search mean, before anything is ranked.
pub(super) struct Reading<'a, 'q> {
    pub parsed: ParsedQuery<'q>,
    /// References the text names outright, such as by a pasted DOI.
    pub jumped: Vec<RecordHit<'a>>,
    pub pasted: Option<PastedList<'a>>,
    /// The references its filters allow, or none for a text without filters.
    pub allowed: Option<HashSet<&'a ItemRef>>,
}

/// The one reading of a search. The picker, commands and AI apps search what
/// the engine has published, and the Library window searches its own rows.
pub(super) fn read<'a, 'q>(
    engine: &Engine,
    state: &'a State,
    text: &'q str,
    scope: SearchScope<'_>,
    cancel: &Cancellation,
) -> Result<Reading<'a, 'q>, EngineError> {
    let stop = || cancel.is_cancelled();
    let cancelled = || EngineError::from(ErrorCode::Cancelled);
    let parsed = ParsedQuery::parse(text, &stop).ok_or_else(cancelled)?;
    let allowed = filter_items(engine, state, &parsed, scope, cancel)?;
    let mut jumped = Vec::new();
    let mut pasted = None;
    if !parsed.has_filters() {
        jumped = state
            .index
            .exact_reference_hits(text, scope, &stop)
            .ok_or_else(cancelled)?;
        if jumped.is_empty() {
            pasted = state
                .index
                .pasted_list_within(text, scope, &stop)
                .ok_or_else(cancelled)?;
        }
    }
    Ok(Reading {
        parsed,
        jumped,
        pasted,
        allowed,
    })
}

impl Engine {
    /// Which of the Library window's rows `text` finds, best first.
    pub(crate) fn find_rows(
        &self,
        text: &str,
        rows: &HashSet<&ItemRef>,
    ) -> Result<(Vec<ItemRef>, Vec<crate::UnreadPdfs>), EngineError> {
        let state = self.state()?;
        let index = &state.index;
        let scope = SearchScope {
            libraries: None,
            items: Some(rows),
        };
        let found = read(self, &state, text, scope, &Cancellation::default())?;
        let scope = SearchScope {
            items: found.allowed.as_ref().or(scope.items),
            ..scope
        };
        let (content, unread) = self.search_content(&state, scope, Default::default());
        let hits = match found.pasted {
            _ if !found.jumped.is_empty() => found.jumped,
            Some(list) => list.hits,
            None => {
                index
                    .search_parsed(
                        &found.parsed,
                        rows.len(),
                        scope,
                        SearchOptions {
                            content: content.as_deref(),
                            ..Default::default()
                        },
                        &|| false,
                    )
                    .ok_or(ErrorCode::Cancelled)?
                    .0
            }
        };
        Ok((
            hits.into_iter().map(|hit| hit.item.object.id().clone()).collect(),
            unread,
        ))
    }
}

fn filter_items<'a>(
    engine: &Engine,
    state: &'a State,
    query: &ParsedQuery<'_>,
    scope: SearchScope<'_>,
    cancel: &Cancellation,
) -> Result<Option<HashSet<&'a ItemRef>>, EngineError> {
    if query.filters.is_empty() {
        return Ok(None);
    }
    let snapshot = state.index.snapshot();
    let matches = |filter: &Filter| -> Result<HashSet<&'a ItemRef>, EngineError> {
        let mut items = HashSet::new();
        match filter {
            Filter::Collection(value) => {
                items.extend(
                    collections(state, value, scope.libraries)
                        .into_iter()
                        .flat_map(|c| &c.items),
                );
            }
            Filter::Library(value) => {
                let named = engine.libraries_named(state, value);
                let ids: HashSet<_> = named.iter().map(|(id, _)| *id).collect();
                let known = snapshot.objects().iter().map(|item| item.object.id());
                items.extend(known.filter(|id| ids.contains(&id.library)));
            }
            _ => {
                for item in snapshot.objects() {
                    cancel.check()?;
                    match (filter, &item.object) {
                        (Filter::Type(types), LibraryObject::Record(record))
                            if record
                                .csl
                                .get("type")
                                .and_then(serde_json::Value::as_str)
                                .is_some_and(|kind| {
                                    types.iter().any(|wanted| {
                                        wanted == kind
                                            || ibis_core::search::query::type_aliases(kind)
                                                .split_whitespace()
                                                .any(|alias| alias == wanted)
                                    })
                                }) =>
                        {
                            items.insert(&record.id);
                        }
                        (Filter::Has(Holding::Doi), LibraryObject::Record(record))
                            if ibis_core::identifier::record_doi(record).is_some() =>
                        {
                            items.insert(&record.id);
                        }
                        (Filter::Has(Holding::Pdf), LibraryObject::Attachment(attachment))
                            if attachment.media_type.eq_ignore_ascii_case("application/pdf") =>
                        {
                            items.extend(attachment.parent.as_ref());
                        }
                        (Filter::Has(Holding::Notes), LibraryObject::Note(note)) => {
                            items.extend(note.parent.as_ref());
                        }
                        (Filter::Has(Holding::Notes), LibraryObject::Record(record))
                            if record
                                .csl
                                .get("note")
                                .and_then(serde_json::Value::as_str)
                                .is_some_and(|note| !note.trim().is_empty()) =>
                        {
                            items.insert(&record.id);
                        }
                        _ => {}
                    }
                }
            }
        }
        if let Some(kind) = child_kind(filter)
            && let Some((zotero, _)) = state.zotero_search.as_ref()
        {
            items.extend(snapshot.objects().iter().filter_map(|object| {
                let id = object.object.id();
                zotero
                    .holding_parents(&id.library, kind)
                    .is_some_and(|parents| parents.contains(&id.key))
                    .then_some(object.object.id())
            }));
        }
        Ok(items)
    };
    let mut selected: HashSet<_> = snapshot
        .objects()
        .iter()
        .filter_map(|object| match &object.object {
            LibraryObject::Record(record)
                if scope.libraries.is_none_or(|ids| ids.contains(&record.id.library))
                    && scope.items.is_none_or(|items| items.contains(&record.id)) =>
            {
                Some(&record.id)
            }
            _ => None,
        })
        .collect();
    for (filter, negated) in &query.filters {
        let matched = matches(filter)?;
        let kind = child_kind(filter);
        selected.retain(|item| {
            if matched.contains(item) {
                return !negated;
            }
            // An unknown inventory proves neither presence nor absence.
            *negated
                && kind.is_none_or(|kind| {
                    !state
                        .libraries
                        .get(&item.library)
                        .is_some_and(|info| info.zotero.is_some())
                        || state
                            .zotero_search
                            .as_ref()
                            .is_some_and(|(zotero, _)| zotero.holding_parents(&item.library, kind).is_some())
                })
        });
    }
    Ok(Some(selected))
}

pub(super) fn hints(
    state: &State,
    query: &ParsedQuery<'_>,
    scope: SearchScope<'_>,
    cancel: &Cancellation,
) -> Result<Vec<(String, usize)>, EngineError> {
    let snapshot = state.index.snapshot();
    let Some(field) = query.hint else { return Ok(Vec::new()) };
    let mut places = Vec::new();
    let mut counts: BTreeMap<String, HashSet<ItemRef>> = BTreeMap::new();
    let mut add = |name: String, id: &ItemRef| {
        if name.trim().is_empty() {
            return;
        }
        counts.entry(name).or_default().insert(id.clone());
    };
    let in_scope = |id: &ItemRef| {
        scope.libraries.is_none_or(|ids| ids.contains(&id.library)) && scope.items.is_none_or(|ids| ids.contains(id))
    };
    for object in snapshot.objects() {
        cancel.check()?;
        match (&object.object, field.kind) {
            (LibraryObject::Record(record), FieldKind::Text(MatchField::Author)) if in_scope(&record.id) => {
                for author in record.summary().authors.into_iter().filter(|author| !author.others) {
                    add(author.name, &record.id);
                }
            }
            (LibraryObject::Record(record), FieldKind::Text(MatchField::Container)) if in_scope(&record.id) => {
                if let Some(journal) = record.csl.get("container-title").and_then(serde_json::Value::as_str) {
                    add(ibis_core::model::strip_markup(journal), &record.id);
                }
            }
            (LibraryObject::Record(record), FieldKind::Text(MatchField::Keyword)) if in_scope(&record.id) => {
                if let Some(keywords) = record.csl.get("keyword").and_then(serde_json::Value::as_str) {
                    for tag in keywords.split([',', ';']) {
                        add(tag.trim().to_owned(), &record.id);
                    }
                }
            }
            (LibraryObject::Tag(tag), FieldKind::Text(MatchField::Keyword)) => {
                for id in tag.items.iter().filter(|id| in_scope(id)) {
                    add(tag.name.clone(), id);
                }
            }
            (LibraryObject::Collection(collection), FieldKind::Collection) => {
                let items: HashSet<_> = collection.items.iter().filter(|id| in_scope(id)).collect();
                if !items.is_empty() && !collection.name.trim().is_empty() {
                    places.push((collection, items.len()));
                }
            }
            _ => {}
        }
    }
    // Count each collection separately. Resolve only the five hints we show.
    if !places.is_empty() {
        places.sort_by_key(|(place, count)| (std::cmp::Reverse(*count), normalize(&place.name)));
        return Ok(places
            .into_iter()
            .take(5)
            .map(|(place, count)| {
                let id = qualified_id(&place.id);
                let name = unambiguous_name(state, &place.name, &id)
                    .map_or_else(|| format!("{} ({id})", place.name.trim()), str::to_owned);
                (name, count)
            })
            .collect());
    }
    let mut counts: Vec<_> = counts.into_iter().map(|(name, items)| (name, items.len())).collect();
    counts.sort_by_key(|(name, count)| (std::cmp::Reverse(*count), normalize(name)));
    counts.truncate(5);
    Ok(counts)
}

/// Explicit tag and collection options, before filters in the query itself.
pub(super) fn scope<'a>(
    state: &'a State,
    request: &SearchRequest,
    cancel: &Cancellation,
) -> Result<(Option<HashSet<&'a ItemRef>>, Vec<CollectionMatch>), EngineError> {
    let tag = request.tag.as_ref().map(|tag| tag.trim().to_lowercase());
    // The resolver folds names and keys, but library IDs are case sensitive.
    let collection = request.collection.as_deref();
    if tag.is_none() && collection.is_none() {
        return Ok((None, Vec::new()));
    }
    let snapshot = state.index.snapshot();
    let mut tagged = HashSet::new();
    if let Some(tag) = &tag {
        for object in snapshot.objects() {
            cancel.check()?;
            if let LibraryObject::Tag(found) = &object.object
                && request
                    .libraries
                    .as_ref()
                    .is_none_or(|scope| scope.contains(&found.id.library))
                && *tag == found.name.to_lowercase()
            {
                tagged.extend(&found.items);
            }
        }
    }
    let matched = collection.map_or_else(Vec::new, |value| {
        collections(state, value, request.libraries.as_deref())
    });
    let choices = if matched.len() > 1 {
        matched
            .iter()
            .map(|found| CollectionMatch {
                key: collection_key(&found.id).to_owned(),
                name: found.name.clone(),
                library: found.id.library.clone(),
                library_name: state.libraries.get(&found.id.library).map_or_else(
                    || "Library".into(),
                    |info| {
                        if info.zotero == Some(ZoteroLibrary::User) {
                            "My Library".into()
                        } else {
                            library_name(info, None)
                        }
                    },
                ),
                parent: found
                    .parent
                    .as_ref()
                    .and_then(|id| snapshot.get(id))
                    .and_then(|parent| match &parent.object {
                        LibraryObject::Collection(parent) => Some(parent.name.clone()),
                        _ => None,
                    }),
            })
            .collect()
    } else {
        Vec::new()
    };
    let items = if collection.is_some() {
        matched
            .into_iter()
            .flat_map(|found| &found.items)
            .filter(|item| tag.is_none() || tagged.contains(*item))
            .collect()
    } else {
        tagged
    };
    Ok((Some(items), choices))
}
