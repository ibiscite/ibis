use super::*;

use ibis_core::contract::home::{
    HomeLibraryPage, HomeLibraryRequest, LibraryButton, LibraryCommand, LibraryInput, LibraryRow,
};
use ibis_core::contract::{Fingerprint, LibraryId};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(tag = "version")]
enum Saved {
    #[serde(rename = "1")]
    V1 { query: Filter },
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Filter {
    query: String,
    collection: String,
    trash: bool,
    sort: Sort,
    source: Option<LibraryId>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
enum Sort {
    #[default]
    Relevance,
    Title,
    Year,
}

#[derive(Default)]
pub(crate) struct Browser {
    page: Option<HomeLibraryPage>,
    filter: Filter,
    // Hold only the revisions actually shown, never trust rows from the client.
    shown: BTreeMap<String, Option<Fingerprint>>,
    selected: Vec<String>,
    source: Option<LibraryId>,
    preview: Vec<Item>,
    undo: Vec<Item>,
}

fn text(record: &Record, key: &str) -> String {
    record
        .csl
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn year(record: &Record) -> String {
    record
        .csl
        .get("issued")
        .and_then(|v| v.pointer("/date-parts/0/0"))
        .map(|y| y.as_str().map(str::to_owned).unwrap_or_else(|| y.to_string()))
        .unwrap_or_default()
}

fn byline(record: &Record) -> String {
    record
        .csl
        .get("author")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|a| a.get("literal").or_else(|| a.get("family")).and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(", ")
}

fn key(record: &Record) -> String {
    record.citation_key().ok().flatten().unwrap_or_default().to_owned()
}

fn row(item: &Item, selected: bool) -> LibraryRow {
    let r = &item.record;
    LibraryRow {
        id: r.id.key.clone(),
        title: ibis_core::model::strip_markup(&text(r, "title")),
        detail: [byline(r), year(r), key(r), item.collection.clone()]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
        selected,
    }
}

fn input(words: Words, id: &str, value: String, choices: Vec<String>) -> LibraryInput {
    LibraryInput {
        label: words.get(id),
        value,
        choices,
    }
}

fn choices(words: Words, id: &str, options: &[&str], index: usize) -> LibraryInput {
    let choices: Vec<_> = options.iter().map(|id| words.get(id)).collect();
    input(words, id, choices[index].clone(), choices)
}

fn button(words: Words, command: LibraryCommand, id: &str) -> LibraryButton {
    LibraryButton {
        label: words.get(id),
        command,
    }
}

// An editor row is a view over committed objects, never a second record store.
#[derive(Clone)]
struct Item {
    record: Record,
    collection: String,
    memberships: Vec<(ItemRef, String)>,
    sources: BTreeSet<String>,
    trash: bool,
    redirect: Option<ItemRef>,
    revision: Option<Fingerprint>,
    proposed: Option<String>,
}
struct Rows {
    id: LibraryId,
    items: BTreeMap<String, Item>,
}

fn rows(db: &rusqlite::Connection, id: &LibraryId) -> Result<Rows, EngineError> {
    let objects = read_objects(db, id)?;
    let review = merge::review(db, id)?;
    let mut groups: BTreeMap<ItemRef, Vec<_>> = BTreeMap::new();
    for object in &objects {
        if let LibraryObject::Collection(group) = object
            && review.resolve(&group.id) == Some(&group.id)
        {
            for member in &group.items {
                groups
                    .entry(member.clone())
                    .or_default()
                    .push((group.id.clone(), group.name.clone()));
            }
        }
    }
    let mut sources: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut stmt = db
        .prepare("SELECT item,source FROM source_links WHERE projection IS NULL")
        .map_err(unavailable)?;
    let mut links = stmt.query([]).map_err(unavailable)?;
    while let Some(row) = links.next().map_err(unavailable)? {
        sources
            .entry(row.get(0).map_err(unavailable)?)
            .or_default()
            .insert(row.get(1).map_err(unavailable)?);
    }
    let mut items = BTreeMap::new();
    for object in objects {
        let LibraryObject::Record(record) = object else {
            continue;
        };
        let trash = review.trashed.contains(&record.id);
        if !trash && review.resolve(&record.id) != Some(&record.id) {
            continue;
        }
        let mut memberships = groups.remove(&record.id).unwrap_or_default();
        memberships.sort();
        let collection = memberships.first().map(|(_, name)| name.clone()).unwrap_or_default();
        let revision = Fingerprint::of_bytes(
            &serde_json::to_vec(&(review.revision(&record.id), &record, &memberships)).map_err(unavailable)?,
        );
        let sources = sources.remove(&record.id.key).unwrap_or_default();
        items.insert(
            record.id.key.clone(),
            Item {
                record,
                collection,
                memberships,
                sources,
                trash,
                redirect: None,
                revision: Some(revision),
                proposed: None,
            },
        );
    }
    Ok(Rows { id: id.clone(), items })
}

fn read(local: &LocalLibrary) -> Result<Rows, EngineError> {
    let tx = local.db.unchecked_transaction().map_err(unavailable)?;
    rows(&tx, &local.id)
}

// Recheck every row inside the same writer transaction as its metadata,
// collection changes and history entries, including the two sides of a merge.
fn commit(local: &mut LocalLibrary, changes: &mut [Item], undo: bool) -> Result<Rows, EngineError> {
    let tx = local
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(unavailable)?;
    let current = rows(&tx, &local.id)?;
    let review = merge::review(&tx, &local.id)?;
    let mut objects = read_objects(&tx, &local.id)?;
    let mut created = BTreeSet::new();
    for item in changes {
        let id = &item.record.id;
        let before = current.items.get(&id.key);
        if id.library != local.id || before.and_then(|i| i.revision.as_ref()) != item.revision.as_ref() {
            return Err(stale_edit());
        }
        if let Some(target) = &item.redirect {
            merge::decide_in(&tx, &review, id, Decision::Redirect(Some(target.clone())))?;
            continue;
        }
        if before.is_some_and(|old| old.trash != item.trash) {
            merge::decide_in(&tx, &review, id, Decision::Trash(item.trash))?;
            continue;
        }
        if before.is_none_or(|old| old.record != item.record) || item.proposed.is_some() {
            let fingerprint = before
                .map(|old| SnapshotObject::new(LibraryObject::Record(old.record.clone())))
                .transpose()
                .map_err(unavailable)?;
            item.record.id = crate::library::store::save_in(
                &tx,
                &local.id,
                &mut objects,
                fingerprint.as_ref().map(|o| (id, &o.fingerprints.full)),
                item.record.csl.clone(),
                item.proposed.as_deref().filter(|s| !s.is_empty()),
                None,
            )?;
        }
        if undo {
            // The editor displays one collection. Restore all original memberships
            // by identity, even when the displayed collection changed order.
            let mut missing: BTreeMap<_, _> = item.memberships.iter().map(|(id, name)| (id, name)).collect();
            for object in &mut objects {
                let LibraryObject::Collection(group) = object else {
                    continue;
                };
                if review.resolve(&group.id) != Some(&group.id) {
                    continue;
                }
                let wanted = missing.remove(&group.id);
                if wanted.is_some_and(|name| name != &group.name) {
                    return Err(stale_edit());
                }
                if group.items.contains(&item.record.id) == wanted.is_some() {
                    continue;
                }
                if wanted.is_some() {
                    group.items.push(item.record.id.clone());
                } else {
                    group.items.retain(|id| id != &item.record.id);
                }
                merge::save(&tx, object)?;
            }
            if !missing.is_empty() {
                return Err(stale_edit());
            }
        } else if before.map_or("", |old| old.collection.as_str()) != item.collection {
            let mut found = item.collection.is_empty();
            for object in &mut objects {
                let LibraryObject::Collection(group) = object else {
                    continue;
                };
                if review.resolve(&group.id) != Some(&group.id) && !created.contains(&group.id) {
                    continue;
                }
                let matches = !item.collection.is_empty() && group.name == item.collection;
                let remove = before
                    .and_then(|old| old.memberships.first())
                    .is_some_and(|(id, _)| id == &group.id);
                if matches {
                    if found {
                        return Err(stale_edit());
                    }
                    found = true;
                    if !group.items.contains(&item.record.id) {
                        group.items.push(item.record.id.clone())
                    }
                } else if remove {
                    group.items.retain(|id| id != &item.record.id)
                } else {
                    continue;
                }
                merge::save(&tx, object)?;
            }
            if !found {
                let group = LibraryObject::Collection(Collection {
                    id: ItemRef {
                        library: local.id.clone(),
                        key: random_id()?,
                    },
                    name: item.collection.clone(),
                    parent: None,
                    items: vec![item.record.id.clone()],
                });
                merge::save(&tx, &group)?;
                created.insert(group.id().clone());
                objects.push(group);
            }
        }
    }
    let after = rows(&tx, &local.id)?;
    let snapshot = merge::snapshot(&tx, objects)?;
    tx.commit().map_err(unavailable)?;
    local.publish(snapshot)?;
    Ok(after)
}

fn edit(library: &Rows, old: Option<&Item>, values: &[String]) -> Result<Item, EngineError> {
    let [title, author, date, cite, collection, venue] = values else {
        return Err(ErrorCode::BadInput.into());
    };
    if title.is_empty() {
        return Err(ErrorCode::BadInput.into());
    }
    let mut item = match old {
        Some(item) => item.clone(),
        None => {
            let mut csl = Csl::new();
            csl.insert("type".into(), json!("article-journal"));
            Item {
                record: Record {
                    id: ItemRef {
                        library: library.id.clone(),
                        key: random_id()?,
                    },
                    added_at: None,
                    csl,
                    citation_keys: vec![],
                    aliases: vec![],
                    warnings: vec![],
                    identifiers: vec![],
                },
                collection: String::new(),
                sources: BTreeSet::new(),
                memberships: vec![],
                proposed: None,
                trash: false,
                redirect: None,
                revision: None,
            }
        }
    };
    let r = &mut item.record;
    item.collection.clone_from(collection);
    r.csl.insert("title".into(), json!(title));
    if *venue != text(r, "container-title") {
        set_text(r, "container-title", venue);
    }
    // Leave structured imported dates and names intact unless edited.
    if *author != byline(r) {
        r.csl.remove("author");
        if !author.is_empty() {
            r.csl.insert("author".into(), json!([{"literal":author}]));
        }
    }
    if *date != year(r) {
        r.csl.remove("issued");
        if !date.is_empty() {
            let number = date
                .parse::<u16>()
                .ok()
                .filter(|n| (1..=9999).contains(n))
                .ok_or(ErrorCode::BadInput)?;
            r.csl.insert("issued".into(), json!({"date-parts":[[number]]}));
        }
    }
    if !cite.is_empty() && !ibis_core::contract::usable_citation_key(cite) {
        return Err(ErrorCode::BadInput.into());
    }
    item.proposed = Some(cite.clone());
    Ok(item)
}

fn set_text(record: &mut Record, name: &str, value: &str) {
    if value.is_empty() {
        record.csl.remove(name);
    } else {
        record.csl.insert(name.into(), json!(value));
    }
}

impl Browser {
    pub(crate) fn turn(
        &mut self,
        settings: &Path,
        request: HomeLibraryRequest,
    ) -> Result<HomeLibraryPage, EngineError> {
        use LibraryCommand::*;
        let words = Words(request.language);
        let mut values = request.values;
        let mut indices = Vec::new();
        let last = self.page.as_ref();
        let revision = last.map_or(0, |p| p.revision);
        if let Some(cmd) = request.command {
            let previous = last
                .filter(|p| {
                    request.revision == revision
                        && p.buttons.iter().any(|b| b.command == cmd)
                        && values.len() == p.fields.len()
                })
                .ok_or(ErrorCode::BadInput)?;
            for (value, field) in values.iter_mut().zip(&previous.fields) {
                if value.len() > 4096 {
                    return Err(ErrorCode::ResourceLimit.into());
                }
                indices.push(if field.choices.is_empty() {
                    *value = value.trim().to_owned();
                    0
                } else {
                    field
                        .choices
                        .iter()
                        .position(|s| s == value)
                        .ok_or(ErrorCode::BadInput)?
                });
            }
            if previous.buttons.iter().any(|b| b.command == Search) {
                let ids: BTreeSet<_> = request.selected.iter().collect();
                self.selected = previous
                    .rows
                    .iter()
                    .filter(|r| ids.contains(&r.id))
                    .map(|r| r.id.clone())
                    .collect();
                if ids.len() != self.selected.len() {
                    return Err(ErrorCode::BadInput.into());
                }
            }
        } else {
            self.selected = request.selected;
            self.preview.clear();
        }
        let mut local = LocalLibrary::connect(&crate::settings::library_root(settings)?)?;
        let mut library = read(&local)?;
        let loaded = crate::settings::load(settings);
        let defaults = crate::settings::Settings::default();
        let saved = loaded.cites().unwrap_or(&defaults);
        let file = match &saved.portable.library {
            Some(LibrarySetting::Bibtex(file)) => Some(file.as_path()),
            _ => None,
        };
        let source = file.filter(|p| p.is_file()).map(ibis_sources::library_id);
        let mut page = HomeLibraryPage {
            revision: revision + 1,
            heading: words.get("local-library"),
            fields: vec![],
            buttons: vec![],
            rows: vec![],
            message: None,
            copy: None,
        };
        let retry = |id: &str, selected: &[String]| {
            let mut page = last.ok_or(ErrorCode::BadInput)?.clone();
            page.copy = None;
            page.message = Some(words.get(id));
            for (f, v) in page.fields.iter_mut().zip(&values) {
                f.value.clone_from(v);
            }
            page.revision += 1;
            for r in &mut page.rows {
                r.selected = selected.contains(&r.id);
            }
            Ok::<_, EngineError>(page)
        };
        let selected: Vec<_> = self
            .selected
            .iter()
            .filter_map(|id| {
                library
                    .items
                    .get(id)
                    .filter(|item| self.shown.get(id) == Some(&item.revision))
            })
            .collect();
        let mut changes = Vec::new();
        let mut browse = true;
        let mut reject = None;
        match request.command {
            None | Some(Cancel) => {}
            Some(Search | SaveSearch) => {
                self.filter = Filter {
                    query: values[0].clone(),
                    collection: values[1].clone(),
                    trash: indices[2] == 1,
                    sort: match indices[3] {
                        1 => Sort::Title,
                        2 => Sort::Year,
                        _ => Sort::Relevance,
                    },
                    source: if indices.get(4) == Some(&1) {
                        self.source.clone()
                    } else {
                        None
                    },
                };
                if request.command == Some(SaveSearch) {
                    browse = false;
                    page.fields.push(input(words, "local-name", String::new(), vec![]));
                    page.buttons.push(button(words, Save, "local-save-search"));
                }
            }
            Some(OpenSearch) => {
                let data: String = local
                    .db
                    .query_row(
                        "SELECT query FROM saved_searches WHERE version=2 AND name=?1",
                        [values.last().ok_or(ErrorCode::BadInput)?],
                        |r| r.get(0),
                    )
                    .map_err(unavailable)?;
                let Saved::V1 { query } =
                    serde_json::from_str(&data).map_err(|_| EngineError::from(ErrorCode::NewerFormat))?;
                self.filter = query;
            }
            Some(Save) if values.len() == 1 => {
                if values[0].is_empty() {
                    reject = Some("local-required");
                } else {
                    let data = serde_json::to_string(&Saved::V1 {
                        query: self.filter.clone(),
                    })
                    .map_err(unavailable)?;
                    if local
                        .db
                        .execute(
                            "INSERT OR IGNORE INTO saved_searches VALUES('filter:'||?1,?1,2,?2)",
                            [&values[0], &data],
                        )
                        .map_err(unavailable)?
                        == 0
                    {
                        reject = Some("local-duplicate-search");
                    }
                }
            }
            Some(Undo) => changes = self.undo.clone(),
            Some(Apply) => changes = self.preview.clone(),
            Some(Import) => {
                if source.is_none() || source != self.source {
                    reject = Some("local-disconnected");
                } else {
                    let loaded = ibis_sources::load_file(file.ok_or(ErrorCode::BadInput)?).map_err(unavailable)?;
                    local.import(&loaded, &crate::Cancellation::default())?;
                    let next = read(&local)?;
                    if next.items.len() == library.items.len()
                        && next.items.iter().all(|(id, i)| {
                            library
                                .items
                                .get(id)
                                .is_some_and(|old| old.revision == i.revision && old.sources == i.sources)
                        })
                    {
                        reject = Some("local-no-change");
                    }
                    library = next;
                }
            }
            Some(cmd) if cmd != New && selected.len() != self.selected.len() => reject = Some("local-stale"),
            Some(Edit) if selected.len() != 1 => reject = Some("local-one"),
            Some(New | Edit) => {
                browse = false;
                let old = if request.command == Some(New) {
                    self.selected.clear();
                    None
                } else {
                    selected.first().copied()
                };
                let mut fields = old
                    .map(|i| {
                        let r = &i.record;
                        [
                            text(r, "title"),
                            byline(r),
                            year(r),
                            key(r),
                            i.collection.clone(),
                            text(r, "container-title"),
                        ]
                    })
                    .unwrap_or_default();
                if old.is_none() {
                    fields[4].clone_from(&self.filter.collection);
                }
                page.fields = [
                    "local-title",
                    "local-author",
                    "local-year",
                    "local-key",
                    "local-collection",
                    "local-venue",
                ]
                .into_iter()
                .zip(fields)
                .map(|(id, value)| input(words, id, value, vec![]))
                .collect();
                page.buttons.push(button(words, Save, "local-save"));
            }
            Some(Save) => match edit(&library, selected.first().copied(), &values) {
                Ok(item) => changes.push(item),
                Err(_) => reject = Some("local-invalid"),
            },
            Some(_) if selected.is_empty() => reject = Some("local-select"),
            Some(Trash | Restore) => {
                for item in &selected {
                    let mut item = (*item).clone();
                    item.trash = request.command == Some(Trash);
                    changes.push(item);
                }
            }
            Some(CopyCitation) => {
                let work = super::Work::local(
                    settings,
                    words,
                    crate::Engine::from_snapshot(merge::committed(&local.db, &local.id)?.into()),
                );
                match work.copy(selected.iter().map(|i| i.record.id.clone()).collect(), None, saved) {
                    Ok(HomeResult::Copied { text, message, .. }) => {
                        page.copy = Some(text);
                        page.message = Some(message);
                    }
                    Err(message) => page.message = Some(message),
                    _ => return Err(ErrorCode::Internal.into()),
                }
            }
            Some(Merge) if selected.len() != 2 => reject = Some("local-pair"),
            Some(Merge) => {
                browse = false;
                let labels: Vec<_> = selected
                    .iter()
                    .map(|i| format!("{} · {}", key(&i.record), text(&i.record, "title")))
                    .collect();
                page.fields.push(input(words, "local-keep", labels[0].clone(), labels));
                page.message = Some(words.get("local-review-merge"));
                page.buttons.push(button(words, Preview, "local-preview"));
            }
            Some(Batch) => {
                browse = false;
                page.fields
                    .push(choices(words, "local-field", &["local-collection", "local-venue"], 0));
                page.fields.push(input(words, "local-value", String::new(), vec![]));
                page.buttons.push(button(words, Preview, "local-preview"));
            }
            Some(Preview) => {
                self.preview.clear();
                if values.len() == 1 {
                    let keep = selected[indices[0]].clone();
                    let mut retire = selected[1 - indices[0]].clone();
                    retire.redirect = Some(keep.record.id.clone());
                    page.message = Some(words.with(
                        "local-before-after",
                        &[("before", &key(&retire.record)), ("after", &key(&keep.record))],
                    ));
                    self.preview = vec![keep, retire];
                } else {
                    for item in selected.iter().copied() {
                        let mut next = item.clone();
                        let before = if indices[0] == 0 {
                            std::mem::replace(&mut next.collection, values[1].clone())
                        } else {
                            let old = text(&next.record, "container-title");
                            set_text(&mut next.record, "container-title", &values[1]);
                            old
                        };
                        if before == values[1] {
                            continue;
                        }
                        let blank = words.get("local-blank");
                        let display = |s: &String| if s.is_empty() { blank.clone() } else { s.clone() };
                        let change = words.with(
                            "local-before-after",
                            &[("before", &display(&before)), ("after", &display(&values[1]))],
                        );
                        page.message.get_or_insert_default().push_str(&format!(
                            "{} · {}\n",
                            text(&item.record, "title"),
                            change
                        ));
                        self.preview.push(next);
                    }
                }
                if self.preview.is_empty() {
                    reject = Some("local-no-change");
                } else {
                    browse = false;
                    page.buttons.push(button(words, Apply, "picker-apply"));
                }
            }
        }
        if !changes.is_empty() {
            match commit(&mut local, &mut changes, request.command == Some(Undo)) {
                Ok(after) => {
                    if request.command == Some(Apply) && changes.iter().all(|i| i.redirect.is_none()) {
                        self.undo = changes
                            .iter()
                            .map(|i| {
                                let mut old = library.items[&i.record.id.key].clone();
                                old.revision = after.items[&i.record.id.key].revision.clone();
                                old
                            })
                            .collect();
                    } else if request.command == Some(Undo) {
                        self.undo.clear();
                    }
                    if request.command == Some(Save) {
                        self.selected = vec![changes[0].record.id.key.clone()];
                    }
                    library = after;
                }
                Err(error)
                    if matches!(
                        error.reason,
                        Some(ErrorReason::AmbiguousKey | ErrorReason::DuplicateKey)
                    ) =>
                {
                    reject = Some("local-key-conflict")
                }
                Err(error) if error.code == ErrorCode::BadInput => reject = Some("local-stale"),
                Err(error) => return Err(error),
            }
        }
        if let Some(id) = reject {
            page = retry(id, &self.selected)?;
        } else if browse {
            self.preview.clear();
            self.browse(&mut page, &library, &local.db, source, words)?;
        } else {
            page.buttons.push(button(words, Cancel, "home-cancel"));
        }
        self.page = Some(page.clone());
        Ok(page)
    }

    fn browse(
        &mut self,
        page: &mut HomeLibraryPage,
        library: &Rows,
        db: &rusqlite::Connection,
        source: Option<LibraryId>,
        words: Words,
    ) -> Result<(), EngineError> {
        use LibraryCommand::*;
        let f = &self.filter;
        let unavailable_source = f.source.is_some() && f.source != source;
        self.source = f.source.clone().or(source.clone());
        page.fields = vec![
            input(words, "local-query", f.query.clone(), vec![]),
            input(words, "local-collection", f.collection.clone(), vec![]),
            choices(
                words,
                "local-view",
                &["local-active", "local-trash"],
                usize::from(f.trash),
            ),
            choices(
                words,
                "local-sort",
                &["local-relevance", "local-title", "local-year"],
                f.sort as usize,
            ),
        ];
        if self.source.is_some() {
            page.fields.push(choices(
                words,
                "local-origin",
                &["local-any", "local-source-file"],
                usize::from(f.source.is_some()),
            ));
        }
        let mut buttons = vec![
            (Search, "local-search"),
            (New, "local-new"),
            (SaveSearch, "local-save-as"),
        ];
        let names = db
            .prepare("SELECT name FROM saved_searches WHERE version=2 ORDER BY name")
            .map_err(unavailable)?
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(unavailable)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(unavailable)?;
        if let Some(first) = names.first() {
            page.fields.push(input(words, "local-saved", first.clone(), names));
            buttons.push((OpenSearch, "local-open-search"));
        }
        if source.is_some() && !unavailable_source {
            buttons.push((Import, "local-import"));
        }
        if !self.undo.is_empty() {
            buttons.push((Undo, "picker-undo"));
        }
        self.shown.clear();
        if unavailable_source {
            page.message = Some(words.get("local-disconnected"));
        } else {
            let mut hits: Vec<_> = library
                .items
                .values()
                .filter(|i| {
                    i.redirect.is_none()
                        && i.trash == f.trash
                        && (f.collection.is_empty() || i.memberships.iter().any(|(_, name)| name == &f.collection))
                        && f.source.as_ref().is_none_or(|s| i.sources.contains(s.as_str()))
                })
                .collect();
            if !f.query.is_empty() {
                let objects = hits.iter().map(|i| LibraryObject::Record(i.record.clone())).collect();
                let snapshot = ibis_core::contract::Snapshot::new(objects).map_err(unavailable)?;
                let index = ibis_core::search::SnapshotIndex::new(snapshot.into());
                hits = index
                    .search(&f.query, hits.len(), None, &|| false)
                    .ok_or(ErrorCode::BadInput)?
                    .into_iter()
                    .filter(|h| !h.partial)
                    .map(|h| &library.items[&h.item.object.id().key])
                    .collect();
            }
            match f.sort {
                Sort::Title => hits.sort_by_cached_key(|i| text(&i.record, "title").to_lowercase()),
                Sort::Year => hits.sort_by_cached_key(|i| std::cmp::Reverse(year(&i.record))),
                Sort::Relevance => {}
            }
            if hits.len() > 200 {
                page.message.get_or_insert_with(|| words.get("local-more"));
                hits.truncate(200);
            }
            for item in hits {
                let id = &item.record.id.key;
                self.shown.insert(id.clone(), item.revision.clone());
                page.rows.push(row(item, self.selected.contains(id)));
            }
            if !page.rows.is_empty() {
                if f.trash {
                    buttons.push((Restore, "local-restore"));
                } else {
                    buttons.extend([
                        (Edit, "local-edit"),
                        (CopyCitation, "local-copy"),
                        (Batch, "local-batch"),
                        (Merge, "local-merge"),
                        (Trash, "local-move-trash"),
                    ]);
                }
            }
        }
        page.buttons = buttons.into_iter().map(|(cmd, id)| button(words, cmd, id)).collect();
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
