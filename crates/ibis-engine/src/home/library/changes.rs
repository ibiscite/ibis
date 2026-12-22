use super::*;
use ibis_core::contract::Fingerprint;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub(super) fn field<'a>(r: &'a Record, name: &str) -> &'a str {
    r.csl.get(name).and_then(Value::as_str).unwrap_or_default()
}

type Links = BTreeMap<String, Vec<String>>;
pub(super) fn sources(
    db: &Connection,
    path: &Path,
    words: Words,
    review: &merge::Review,
    selected: Option<&str>,
    connected: &BTreeMap<String, String>,
    problem: Option<&str>,
) -> Result<(Links, Vec<HomeLibrarySource>), EngineError> {
    let loaded = crate::settings::load(path);
    let active = loaded.cites().ok().and_then(|s| s.portable.library.as_ref());
    let mut names = BTreeMap::new();
    let mut links = Links::new();
    let mut stmt = db
        .prepare("SELECT item,source,projection IS NOT NULL FROM source_links ORDER BY source")
        .map_err(unavailable)?;
    let mut rows = stmt.query([]).map_err(unavailable)?;
    let redirects: BTreeMap<_, _> = review.redirects.iter().map(|(a, b)| (&a.key, &b.key)).collect();
    let disconnected = || words.get("local-disconnected");
    while let Some(row) = rows.next().map_err(unavailable)? {
        let item: String = row.get(0).map_err(unavailable)?;
        let id: String = row.get(1).map_err(unavailable)?;
        let provider: bool = row.get(2).map_err(unavailable)?;
        let key = redirects.get(&item).copied().unwrap_or(&item);
        links.entry(key.clone()).or_default().push(id.clone());
        names.entry(id.clone()).or_insert_with(|| {
            let name = connected.get(&id).cloned().unwrap_or_else(|| {
                words.get(if provider {
                    "picker-native-zotero"
                } else {
                    "home-library-kind-file"
                })
            });
            (
                name,
                if connected.contains_key(&id) {
                    problem.map(str::to_owned)
                } else {
                    Some(disconnected())
                },
            )
        });
    }
    for ids in links.values_mut() {
        ids.dedup();
    }
    for (id, name) in connected {
        names
            .entry(id.clone())
            .or_insert_with(|| (name.clone(), problem.map(str::to_owned)));
    }
    if let Some(LibrarySetting::Bibtex(file)) = active {
        let id = ibis_sources::library_id(&file.canonicalize().unwrap_or_else(|_| file.clone()));
        let name = crate::picker::library_display_name(ibis_core::contract::LibraryKind::File, &file.to_string_lossy());
        names.insert(
            id.as_str().to_owned(),
            (
                name,
                std::fs::File::open(file)
                    .err()
                    .map(|_| disconnected())
                    .or_else(|| problem.map(str::to_owned)),
            ),
        );
    }
    if let Some(id) = selected {
        names
            .entry(id.to_owned())
            .or_insert_with(|| (words.get("home-library-kind-file"), Some(disconnected())));
    }
    Ok((
        links,
        names
            .into_iter()
            .map(|(id, (name, problem))| HomeLibrarySource { id, name, problem })
            .collect(),
    ))
}

// A provider projection and collection membership can change without writing
// the record history. Both belong to the revision a person reviewed.
pub(super) struct Revisions<'a> {
    review: &'a merge::Review,
    extra: BTreeMap<String, Vec<Fingerprint>>,
}
impl<'a> Revisions<'a> {
    pub(super) fn new(
        db: &Connection,
        review: &'a merge::Review,
        objects: &[LibraryObject],
    ) -> Result<Self, EngineError> {
        let mut extra = BTreeMap::<String, Vec<_>>::new();
        for object in objects {
            if let LibraryObject::Collection(c) = object
                && review.resolve(&c.id) == Some(&c.id)
            {
                for item in &c.items {
                    extra
                        .entry(item.key.clone())
                        .or_default()
                        .push(review.revision(&c.id).ok_or_else(stale_edit)?.clone());
                }
            }
        }
        let mut stmt = db
            .prepare("SELECT item,source,external,projection FROM source_links ORDER BY source")
            .map_err(unavailable)?;
        let mut rows = stmt.query([]).map_err(unavailable)?;
        while let Some(row) = rows.next().map_err(unavailable)? {
            let key: String = row.get(0).map_err(unavailable)?;
            for index in 1..=3 {
                if let Some(value) = row.get::<_, Option<String>>(index).map_err(unavailable)? {
                    extra
                        .entry(key.clone())
                        .or_default()
                        .push(Fingerprint::of_bytes(value.as_bytes()));
                }
            }
        }
        Ok(Self { review, extra })
    }
    pub(super) fn get(&self, id: &ItemRef) -> Result<Fingerprint, EngineError> {
        let rev = self.review.revision(id).ok_or_else(stale_edit)?;
        Ok(match self.extra.get(&id.key) {
            None => rev.clone(),
            Some(extra) => Fingerprint::of_bytes(&serde_json::to_vec(&(rev, extra)).map_err(unavailable)?),
        })
    }
}

#[derive(Serialize, Deserialize)]
enum Reverse {
    Save(LibraryObject),
    Trash(ItemRef, bool),
    Split(ItemRef),
}
#[derive(Serialize, Deserialize)]
pub(super) struct Batch {
    count: usize,
    guards: Vec<HomeLibraryItem>,
    reverse: Vec<Reverse>,
}
pub(super) fn undo(db: &Connection, revs: &Revisions) -> Result<Option<Batch>, EngineError> {
    let data: Option<String> = db
        .query_row("SELECT data FROM library_undo", [], |r| r.get(0))
        .optional()
        .map_err(unavailable)?;
    let Some(data) = data else { return Ok(None) };
    let batch: Batch = serde_json::from_str(&data).map_err(unavailable)?;
    Ok(batch
        .guards
        .iter()
        .all(|g| revs.get(&g.item).ok().as_ref() == Some(&g.revision))
        .then_some(batch))
}

fn name(value: &str) -> Result<&str, EngineError> {
    let name = text(value, 256)?;
    if name.is_empty() {
        return Err(ErrorCode::BadInput.into());
    }
    Ok(name)
}
fn set_venue(csl: &mut Csl, value: &str) -> Result<(), EngineError> {
    let venue = text(value, 4096)?;
    if venue.is_empty() {
        csl.remove("container-title");
    } else {
        csl.insert("container-title".into(), json!(venue));
    }
    Ok(())
}
impl Work {
    pub(in crate::home) fn change_library(
        &self,
        change: HomeLibraryChange,
    ) -> Result<(Option<ItemRef>, String), EngineError> {
        use HomeLibraryChange::*;
        let action = match &change {
            Add { .. } => "home-add-reference",
            Edit { .. } => "home-local-edit",
            ImportFiles { .. } => "home-local-import",
            Trash { .. } => "home-local-move-to-trash",
            Restore { .. } => "home-local-restore",
            DeletePermanently { .. } => "home-local-delete-permanently",
            AddToCollection { .. } => "home-local-add-to-collection",
            RemoveFromCollection { .. } => "home-local-remove-from-collection",
            RenameCollection { .. } => "home-local-rename-collection",
            DeleteCollection { .. } => "home-local-delete-collection",
            CreateCollection { .. } => "home-local-new-collection",
            SaveSearch { .. } => "home-local-save-search",
            SetVenue { .. } => "home-local-apply-venue",
            Merge { .. } => "local-merge",
            Undo {} => "picker-undo",
        };
        let message = |count| {
            format!(
                "{} · {}",
                self.words.get(action),
                self.words.counted("home-local-changed", &[("count", count)])
            )
        };
        let mut local = LocalLibrary::connect(&crate::settings::library_root(&self.settings)?)?;
        if let ImportFiles { paths } = change {
            let count = paths.len();
            let item = import_files(&mut local, paths, &self.cancel)?;
            return Ok((item, message(count)));
        }
        let tx = local
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let mut objects = read_objects(&tx, &local.id)?;
        let review = merge::review_objects(&tx, &local.id, &objects)?;
        let revs = Revisions::new(&tx, &review, &objects)?;
        let mut affected = BTreeSet::new();
        let mut reverse = vec![];
        let mut selected = None;
        let mut count = 1;
        let clear_undo = matches!(change, Undo {} | DeletePermanently { .. });
        let restoring = matches!(change, Restore { .. } | DeletePermanently { .. });
        let mut check = |item: &ItemRef, revision: &Fingerprint| {
            if revs.get(item)? != *revision
                || !affected.insert(item.clone())
                || (if restoring {
                    !review.trashed.contains(item)
                } else {
                    review.resolve(item) != Some(item)
                })
            {
                return Err(stale_edit());
            }
            Ok(())
        };
        let items = match &change {
            Trash { items }
            | Restore { items }
            | DeletePermanently { items, .. }
            | SetVenue { items, .. }
            | AddToCollection { items, .. }
            | RemoveFromCollection { items, .. } => {
                if items.is_empty() || items.len() > SELECTION_LIMIT {
                    return Err(ErrorCode::BadInput.into());
                }
                count = items.len();
                items.iter().collect::<Vec<_>>()
            }
            Merge { keep, retire } => vec![keep, retire],
            _ => vec![],
        };
        let mut ids = BTreeSet::new();
        for i in items {
            check(&i.item, &i.revision)?;
            ids.insert(i.item.clone());
        }
        if !ids.is_empty()
            && objects
                .iter()
                .filter_map(LibraryObject::as_record)
                .filter(|r| ids.contains(&r.id))
                .count()
                != ids.len()
        {
            return Err(stale_edit());
        }
        let adding = matches!(change, AddToCollection { .. });
        let deleting = matches!(change, DeleteCollection { .. });
        let trash = matches!(change, Trash { .. });
        match change {
            Add {
                ref title,
                ref author,
                ref year,
                ref notes,
                ref venue,
                ref key,
            }
            | Edit {
                ref title,
                ref author,
                ref year,
                ref notes,
                ref venue,
                ref key,
                ..
            } => {
                let prior = if let Edit {
                    ref item, ref revision, ..
                } = change
                {
                    check(item, revision)?;
                    let obj = objects.iter().find(|o| o.id() == item).ok_or_else(stale_edit)?;
                    Some(SnapshotObject::new(obj.clone()).map_err(unavailable)?)
                } else {
                    None
                };
                let mut fields = edited_fields(
                    prior.as_ref().and_then(|o| o.object.as_record()),
                    title,
                    author,
                    year,
                    notes,
                )?;
                set_venue(&mut fields, venue)?;
                let key = text(key, 256)?;
                let id = crate::library::store::save_in(
                    &tx,
                    &local.id,
                    &mut objects,
                    prior.as_ref().map(|o| (o.object.id(), &o.fingerprints.full)),
                    fields,
                    (!key.is_empty()).then_some(key),
                    None,
                )?;
                selected = Some(id);
            }
            Trash { .. } | Restore { .. } => {
                for id in ids {
                    merge::decide_in(&tx, &review, &id, Decision::Trash(trash))?;
                    reverse.push(Reverse::Trash(id, !trash));
                }
            }
            DeletePermanently { confirmed, .. } => {
                if !confirmed {
                    return Err(ErrorCode::BadInput.into());
                }
                for object in &mut objects {
                    if let LibraryObject::Collection(group) = object
                        && review.resolve(&group.id) == Some(&group.id)
                        && group.items.iter().any(|id| ids.contains(id))
                    {
                        group.items.retain(|id| !ids.contains(id));
                        merge::save(&tx, object)?;
                    }
                }
                for object in &objects {
                    if ids.contains(object.id())
                        || matches!(object,LibraryObject::Attachment(a) if a.parent.as_ref().is_some_and(|p|ids.contains(p)))
                    {
                        tx.execute("DELETE FROM source_links WHERE item=?", [&object.id().key])
                            .map_err(unavailable)?;
                        tx.execute("DELETE FROM objects WHERE id=?", [&object.id().key])
                            .map_err(unavailable)?;
                    }
                }
            }
            Merge { keep, retire } => {
                merge::decide_in(&tx, &review, &retire.item, Decision::Redirect(Some(keep.item.clone())))?;
                reverse.push(Reverse::Split(retire.item));
                selected = Some(keep.item);
            }
            SetVenue { venue, .. } => {
                count = 0;
                for object in &mut objects {
                    if let LibraryObject::Record(r) = object
                        && ids.contains(&r.id)
                    {
                        let projected: bool = tx
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM source_links WHERE item=? AND projection IS NOT NULL)",
                                [&r.id.key],
                                |r| r.get(0),
                            )
                            .map_err(unavailable)?;
                        if projected {
                            return Err(ErrorCode::BadInput.into());
                        }
                        if field(r, "container-title") == venue.trim() {
                            continue;
                        }
                        count += 1;
                        reverse.push(Reverse::Save(LibraryObject::Record(r.clone())));
                        set_venue(&mut r.csl, &venue)?;
                        merge::save(&tx, object)?;
                    }
                }
            }
            CreateCollection { name: label } => {
                let id = ItemRef {
                    library: local.id.clone(),
                    key: random_id()?,
                };
                merge::save(
                    &tx,
                    &LibraryObject::Collection(Collection {
                        id: id.clone(),
                        name: name(&label)?.into(),
                        parent: None,
                        items: vec![],
                    }),
                )?;
                affected.insert(id.clone());
                reverse.push(Reverse::Trash(id, true));
            }
            RenameCollection { ref collection, .. }
            | DeleteCollection { ref collection, .. }
            | AddToCollection { ref collection, .. }
            | RemoveFromCollection { ref collection, .. } => {
                let object = objects
                    .iter_mut()
                    .find(|o| o.id().key == *collection)
                    .ok_or_else(stale_edit)?;
                let id = object.id().clone();
                if review.resolve(&id) != Some(&id) {
                    return Err(stale_edit());
                }
                let old = object.clone();
                let LibraryObject::Collection(group) = object else {
                    return Err(ErrorCode::BadInput.into());
                };
                if let RenameCollection { revision, .. } | DeleteCollection { revision, .. } = &change {
                    check(&id, revision)?;
                    if let RenameCollection { name: label, .. } = &change {
                        count = usize::from(group.name != name(label)?);
                        group.name = name(label)?.into()
                    }
                } else {
                    affected.insert(id.clone());
                    let previous = group.items.len();
                    if adding {
                        for item in &group.items {
                            ids.remove(item);
                        }
                        group.items.extend(ids);
                    } else {
                        group.items.retain(|i| !ids.contains(i));
                    }
                    count = previous.abs_diff(group.items.len());
                }
                if deleting {
                    merge::decide_in(&tx, &review, &id, Decision::Trash(true))?;
                    reverse.push(Reverse::Trash(id, false));
                } else {
                    merge::save(&tx, object)?;
                    if count > 0 {
                        reverse.push(Reverse::Save(old));
                    }
                }
            }
            Undo {} => {
                let batch = undo(&tx, &revs)?.ok_or_else(stale_edit)?;
                count = batch.count;
                for action in batch.reverse {
                    match action {
                        Reverse::Save(object) => merge::save(&tx, &object)?,
                        Reverse::Trash(id, value) => merge::decide_in(&tx, &review, &id, Decision::Trash(value))?,
                        Reverse::Split(id) => merge::decide_in(&tx, &review, &id, Decision::Redirect(None))?,
                    }
                }
            }
            SaveSearch { name: label, mut query } => {
                if query.saved_search.is_some() {
                    return Err(ErrorCode::BadInput.into());
                }
                text(&query.query, 4096)?;
                query.selected = None;
                query.offset = 0;
                tx.execute(
                    "INSERT INTO saved_searches VALUES(?,?,?,?)",
                    params![
                        random_id()?,
                        name(&label)?,
                        SAVED_SEARCH_VERSION,
                        serde_json::to_string(&query).map_err(unavailable)?
                    ],
                )
                .map_err(unavailable)?;
            }
            ImportFiles { .. } => unreachable!(),
        }
        self.cancel.check()?;
        if clear_undo || !reverse.is_empty() {
            tx.execute("DELETE FROM library_undo", []).map_err(unavailable)?;
        }
        let after = read_objects(&tx, &local.id)?;
        if !reverse.is_empty() {
            let review = merge::review_objects(&tx, &local.id, &after)?;
            let revs = Revisions::new(&tx, &review, &after)?;
            let guards = affected
                .into_iter()
                .map(|item| {
                    Ok(HomeLibraryItem {
                        revision: revs.get(&item)?,
                        item,
                    })
                })
                .collect::<Result<_, EngineError>>()?;
            tx.execute(
                "INSERT INTO library_undo VALUES(1,?)",
                [serde_json::to_string(&Batch { guards, reverse, count }).map_err(unavailable)?],
            )
            .map_err(unavailable)?;
        }
        let snapshot = merge::snapshot(&tx, after)?;
        tx.commit().map_err(unavailable)?;
        local.publish(snapshot)?;
        Ok((selected, message(count)))
    }
}
