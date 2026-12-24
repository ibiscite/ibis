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
    let away: BTreeSet<_> = review.away.iter().map(|id| &id.key).collect();
    let disconnected = || words.get("local-disconnected");
    while let Some(row) = rows.next().map_err(unavailable)? {
        let item: String = row.get(0).map_err(unavailable)?;
        let id: String = row.get(1).map_err(unavailable)?;
        let provider: bool = row.get(2).map_err(unavailable)?;
        if away.contains(&item) {
            continue;
        }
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
        let id = ibis_sources::named_library_id(file);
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

// A provider projection, collection membership and what the source last said
// under a person's correction can change without writing the record history.
// All belong to the revision a person reviewed.
pub(super) struct Revisions<'a> {
    pub(super) review: &'a merge::Review,
    extra: BTreeMap<String, Vec<Fingerprint>>,
    /// The files and highlights that deleting a reference in the Trash for good
    /// takes with it.
    gone: BTreeMap<String, Vec<Fingerprint>>,
    projected: BTreeSet<String>,
}
impl<'a> Revisions<'a> {
    pub(super) fn new(
        db: &Connection,
        review: &'a merge::Review,
        objects: &[LibraryObject],
    ) -> Result<Self, EngineError> {
        let mut projected = BTreeSet::new();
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
            .prepare("SELECT item,source,external,projection,base FROM source_links ORDER BY source")
            .map_err(unavailable)?;
        let mut rows = stmt.query([]).map_err(unavailable)?;
        while let Some(row) = rows.next().map_err(unavailable)? {
            let key: String = row.get(0).map_err(unavailable)?;
            for index in 1..=4 {
                if let Some(value) = row.get::<_, Option<String>>(index).map_err(unavailable)? {
                    if index == 3 {
                        projected.insert(key.clone());
                    }
                    extra
                        .entry(key.clone())
                        .or_default()
                        .push(Fingerprint::of_bytes(value.as_bytes()));
                }
            }
        }
        let mut gone = BTreeMap::<String, Vec<_>>::new();
        let mut owners = BTreeMap::new();
        for item in &review.trashed {
            owners.insert(item.key.clone(), item.key.clone());
        }
        for object in objects {
            if let LibraryObject::Attachment(file) = object
                && let Some(parent) = &file.parent
                && review.trashed.contains(parent)
            {
                owners.insert(file.id.key.clone(), parent.key.clone());
                gone.entry(parent.key.clone())
                    .or_default()
                    .push(review.revision(&file.id).ok_or_else(stale_edit)?.clone());
            }
        }
        let mut stmt = db
            .prepare(
                "SELECT item, id, highlights.data, anchors.data FROM highlights
                 LEFT JOIN anchors ON highlight=id WHERE item IS NOT NULL ORDER BY id, revision",
            )
            .map_err(unavailable)?;
        let mut rows = stmt.query([]).map_err(unavailable)?;
        while let Some(row) = rows.next().map_err(unavailable)? {
            let Some(owner) = owners.get(&row.get::<_, String>(0).map_err(unavailable)?) else {
                continue;
            };
            let id: String = row.get(1).map_err(unavailable)?;
            let bytes = |at| {
                let value = row.get_ref(at).map_err(unavailable)?;
                value.as_bytes_or_null().map_err(unavailable)
            };
            let highlight = serde_json::to_vec(&(id, bytes(2)?, bytes(3)?)).map_err(unavailable)?;
            gone.entry(owner.clone())
                .or_default()
                .push(Fingerprint::of_bytes(&highlight));
        }
        Ok(Self {
            review,
            extra,
            gone,
            projected,
        })
    }

    pub(super) fn key_only(&self, id: &ItemRef) -> bool {
        self.projected.contains(&id.key)
    }
    pub(super) fn get(&self, id: &ItemRef) -> Result<Fingerprint, EngineError> {
        let rev = self.review.revision(id).ok_or_else(stale_edit)?;
        Ok(match self.extra.get(&id.key) {
            None => rev.clone(),
            Some(extra) => Fingerprint::of_bytes(&serde_json::to_vec(&(rev, extra)).map_err(unavailable)?),
        })
    }
    /// What a person sees of a reference in the Trash. Undo never compares
    /// this, or a highlight made since would keep it in the Trash.
    pub(super) fn in_trash(&self, id: &ItemRef) -> Result<Fingerprint, EngineError> {
        let seen = (self.get(id)?, self.gone.get(&id.key));
        Ok(Fingerprint::of_bytes(&serde_json::to_vec(&seen).map_err(unavailable)?))
    }
}

#[derive(Serialize, Deserialize)]
pub(super) enum Reverse {
    Key(ItemRef, Vec<ibis_core::contract::CitationKey>, Vec<String>),
    Save(LibraryObject),
    Trash(ItemRef, bool),
    Split(ItemRef),
    /// Whether it was gone from the source it belonged to.
    Source(ItemRef, bool),
    Preferred(ItemRef, Option<String>),
}
#[derive(Serialize, Deserialize)]
pub(super) struct Batch {
    /// Two changes that do the same are still two: an old window's Undo names one of them.
    id: String,
    pub action: String,
    count: usize,
    guards: Vec<HomeLibraryItem>,
    reverse: Vec<Reverse>,
}
impl Batch {
    pub(super) fn offer(&self, change: Fingerprint, words: Words) -> HomeLibraryUndo {
        HomeLibraryUndo {
            // "Attach PDF…" opened a window; taking it back does not.
            label: words.with(
                "home-local-undo",
                &[("action", words.get(&self.action).trim_end_matches('…'))],
            ),
            change,
        }
    }
}
/// The last change, by its name, while nothing it touched has changed since.
pub(super) fn undo(db: &Connection, revs: &Revisions) -> Result<Option<(Fingerprint, Batch)>, EngineError> {
    let data: Option<String> = db
        .query_row("SELECT data FROM library_undo", [], |r| r.get(0))
        .optional()
        .map_err(unavailable)?;
    let Some((batch, data)) = data.and_then(|data| Some((serde_json::from_str::<Batch>(&data).ok()?, data))) else {
        return Ok(None);
    };
    Ok(batch
        .guards
        .iter()
        .all(|g| revs.get(&g.item).ok().as_ref() == Some(&g.revision))
        .then(|| (Fingerprint::of_bytes(data.as_bytes()), batch)))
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
    pub(in crate::home) fn change_library(&self, change: HomeLibraryChange) -> Result<HomeResult, EngineError> {
        use HomeLibraryChange::*;
        let change = match change {
            ReadIntake { paths, text, target } => {
                return self.read_intake(intake::Inputs::given(paths, text, target)?, None, Default::default());
            }
            LookUpIntake { revision, picks } => {
                use ibis_os::sync::MutexExt;
                let again = {
                    let pending = self.intake.recover_lock();
                    pending.as_ref().map(|p| p.again(revision, &picks))
                };
                let (mut inputs, decided) = again.ok_or_else(stale_edit)??;
                inputs.online = true;
                return self.read_intake(inputs, None, decided);
            }
            change => change,
        };
        let intake = matches!(change, SaveIntake { .. });
        let action = match &change {
            Save { draft } => {
                if draft.original.is_some() {
                    "home-local-edit"
                } else {
                    "home-add-reference"
                }
            }
            ReadIntake { .. } | LookUpIntake { .. } => unreachable!(),
            // Named by what was saved, below.
            SaveIntake { .. } => "",
            PreferPdf { .. } => "intake-prefer",
            UnlinkPdf { .. } => "intake-unlink",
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
            Undo { .. } => "picker-undo",
        };
        let message = |count| {
            if intake {
                return self.words.counted("intake-saved", &[("count", count)]);
            }
            format!(
                "{} · {}",
                self.words.get(action),
                self.words.counted("home-local-changed", &[("count", count)])
            )
        };
        let mut undone = action;
        let mut local = LocalLibrary::connect(&crate::settings::library_root(&self.settings)?)?;
        let tx = local
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let mut objects = read_objects(&tx, &local.id)?;
        let review = merge::review_objects(&tx, &local.id, &objects)?;
        review.follow(&mut objects);
        let revs = Revisions::new(&tx, &review, &objects)?;
        let mut affected = BTreeSet::new();
        let mut reverse = vec![];
        let mut reviewed = None;
        let mut selected = None;
        let mut count = 1;
        let clear_undo = matches!(change, Undo { .. } | DeletePermanently { .. });
        let restoring = matches!(change, Restore { .. } | DeletePermanently { .. });
        let mut check = |item: &ItemRef, revision: &Fingerprint| {
            let now = if restoring { revs.in_trash(item) } else { revs.get(item) };
            if now? != *revision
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
            Save { draft } => {
                let prior = draft
                    .original
                    .as_ref()
                    .and_then(|o| objects.iter().find(|obj| obj.id() == &o.item))
                    .cloned()
                    .map(SnapshotObject::new)
                    .transpose()
                    .map_err(unavailable)?;
                let record = prior.as_ref().and_then(|obj| obj.object.as_record());
                let key_only = record.is_some_and(|r| revs.key_only(&r.id));
                let mut form = Box::new(fields::form(self.words, record, Some(draft), None, key_only));
                if let Some(original) = &form.original
                    && (record.is_none() || check(&original.item, &original.revision).is_err())
                {
                    form.problem = Some(self.words.error(stale_edit()));
                    return Ok(HomeResult::RecordProblems { form });
                }
                let Some((fields, key)) = fields::checked(&mut form, self.words, record) else {
                    return Ok(HomeResult::RecordProblems { form });
                };
                let saved = crate::library::store::save_in(
                    &tx,
                    &local.id,
                    &mut objects,
                    prior.as_ref().map(|o| (o.object.id(), &o.fingerprints.full)),
                    fields,
                    key.as_deref(),
                    None,
                );
                let id = match saved {
                    Ok(id) => id,
                    Err(error) if error.code == ErrorCode::BadInput => {
                        if error.reason == Some(ErrorReason::DuplicateKey) {
                            if let Some(key) = form.fields.iter_mut().find(|f| f.id == fields::KEY) {
                                key.problem = Some(self.words.get("record-duplicate-key"));
                            }
                        } else {
                            form.problem = Some(self.words.error(error));
                        }
                        return Ok(HomeResult::RecordProblems { form });
                    }
                    Err(error) => return Err(error),
                };
                if let Some(prior) = prior {
                    if key_only {
                        let r = prior.object.as_record().ok_or_else(stale_edit)?;
                        reverse.push(Reverse::Key(id.clone(), r.citation_keys.clone(), r.aliases.clone()));
                    } else {
                        reverse.push(Reverse::Save(prior.object));
                    }
                } else {
                    affected.insert(id.clone());
                    reverse.push(Reverse::Trash(id.clone(), true));
                }
                selected = Some(id);
            }
            Trash { .. } | Restore { .. } => {
                for id in ids {
                    merge::decide_in(&tx, &review, &id, Decision::Trash(trash))?;
                    // Taken out of the Trash when no source offers it: now it is the person's.
                    if !trash
                        && review.away.contains(&id)
                        && let Some(gone) = merge::own(&tx, &id.key)?
                    {
                        reverse.push(Reverse::Source(id.clone(), gone));
                    }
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
                        tx.execute("DELETE FROM preferred_pdfs WHERE parent=?", [&object.id().key])
                            .map_err(unavailable)?;
                        tx.execute("DELETE FROM source_links WHERE item=?", [&object.id().key])
                            .map_err(unavailable)?;
                        tx.execute("DELETE FROM objects WHERE id=?", [&object.id().key])
                            .map_err(unavailable)?;
                    }
                }
            }
            Merge { keep, retire } => {
                merge::decide_in(&tx, &review, &retire.item, Decision::Redirect(Some(keep.item.clone())))?;
                // The person joined these, so neither source can take the result away.
                if let Some(gone) = merge::own(&tx, &keep.item.key)? {
                    reverse.push(Reverse::Source(keep.item.clone(), gone));
                }
                reverse.push(Reverse::Split(retire.item));
                selected = Some(keep.item);
            }
            SetVenue { venue, .. } => {
                count = 0;
                for object in &mut objects {
                    if let LibraryObject::Record(r) = object
                        && ids.contains(&r.id)
                    {
                        if revs.key_only(&r.id) {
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
            PreferPdf { ref file } | UnlinkPdf { ref file } => {
                check(&file.item, &file.revision)?;
                let parent = intake::parent(&objects, &file.item)?.clone();
                if review.resolve(&parent) != Some(&parent) {
                    return Err(stale_edit());
                }
                if matches!(change, PreferPdf { .. }) {
                    reverse.push(Reverse::Preferred(
                        parent.clone(),
                        LocalLibrary::preferred_pdf(&tx, &parent)?,
                    ));
                    intake::prefer(&tx, &parent, Some(&file.item.key))?;
                } else {
                    merge::decide_in(&tx, &review, &file.item, Decision::Trash(true))?;
                    reverse.push(Reverse::Trash(file.item.clone(), false));
                }
                selected = Some(parent);
            }
            Undo { change } => {
                let last = undo(&tx, &revs)?.filter(|(last, _)| *last == change);
                let (_, batch) = last.ok_or_else(stale_edit)?;
                count = batch.count;
                for action in batch.reverse {
                    match action {
                        Reverse::Key(id, keys, aliases) => {
                            let object = objects.iter_mut().find(|o| o.id() == &id).ok_or_else(stale_edit)?;
                            let LibraryObject::Record(r) = object else {
                                return Err(stale_edit());
                            };
                            r.citation_keys = keys;
                            r.aliases = aliases;
                            crate::library::store::save_projection(&tx, object)?;
                        }
                        Reverse::Save(object) => merge::save(&tx, &object)?,
                        Reverse::Trash(id, value) => merge::decide_in(&tx, &review, &id, Decision::Trash(value))?,
                        Reverse::Preferred(id, prior) => intake::prefer(&tx, &id, prior.as_deref())?,
                        Reverse::Source(id, gone) => merge::disown(&tx, &id.key, gone)?,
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
            ReadIntake { .. } | LookUpIntake { .. } => unreachable!(),
            SaveIntake { revision, picks } => {
                use ibis_os::sync::MutexExt;
                // Held until the commit, so a failed save can be tried again.
                let pending = self.intake.recover_lock();
                let proposal = pending
                    .as_ref()
                    .filter(|p| p.revision() == revision)
                    .ok_or_else(stale_edit)?;
                let saved = if proposal.joins_two_works(&picks)? {
                    Err("intake-two-works")
                } else {
                    match proposal.save(self, &tx, &local.id, &mut objects, &revs, picks.clone()) {
                        Ok(saved) => Ok(saved),
                        Err(error) if error.reason == Some(ErrorReason::AdditionChanged) => Err("intake-changed"),
                        Err(error) => return Err(error),
                    }
                };
                let saved = match saved {
                    Ok(saved) => saved,
                    Err(why) => {
                        let (mut inputs, decided) = proposal.again(revision, &picks)?;
                        inputs.send_nothing();
                        drop(pending);
                        drop(tx);
                        return self.read_intake(inputs, Some(why), decided);
                    }
                };
                affected = saved.affected;
                reverse = saved.reverse;
                selected = saved.item;
                count = saved.count;
                undone = saved.action;
                reviewed = Some(pending);
            }
        }
        self.cancel.check()?;
        if clear_undo || !reverse.is_empty() {
            tx.execute("DELETE FROM library_undo", []).map_err(unavailable)?;
        }
        let mut after = read_objects(&tx, &local.id)?;
        let mut undo = None;
        if !reverse.is_empty() {
            let review = merge::review_objects(&tx, &local.id, &after)?;
            review.follow(&mut after);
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
            let batch = Batch {
                id: random_id()?,
                action: undone.into(),
                count,
                guards,
                reverse,
            };
            let data = serde_json::to_string(&batch).map_err(unavailable)?;
            tx.execute("INSERT INTO library_undo VALUES(1,?)", [&data])
                .map_err(unavailable)?;
            undo = Some(batch.offer(Fingerprint::of_bytes(data.as_bytes()), self.words));
        }
        // A change that cannot be read back is not saved. Nothing after the
        // commit can fail, so a saved change is never reported as a problem.
        merge::snapshot(&tx, after)?;
        self.cancel.check()?;
        crate::library::store::commit(tx)?;
        if let Some(mut pending) = reviewed {
            pending.take();
        }
        Ok(HomeResult::LibraryChanged {
            item: selected,
            message: message(count),
            undo,
        })
    }
}
