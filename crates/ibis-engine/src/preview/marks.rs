//! What a person marked in a PDF. A highlight belongs to the reference it was
//! made on, and an anchor says where it is in one exact PDF, by its contents.
//! So it survives a moved file, another key and a merge. Two references with
//! the same PDF keep their own, because access goes through the reference.
use super::{PreviewDocument, PreviewRect, contract::PreviewSelectionPage};
use crate::library::{identity::random_id, merge, store};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, LibraryId};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Whose highlights to read, and in which PDF.
pub(crate) struct Paper<'a> {
    /// None for a PDF that belongs to no reference yet.
    pub reference: Option<&'a ItemRef>,
    /// Also those made before the PDF had a reference. Only the person's own
    /// window asks for them; an AI app reads what a reference it may see has.
    pub unowned: bool,
    /// The place of the PDF in its reference or on disk. It tells a PDF that
    /// changed from another PDF of the same reference.
    pub slot: &'a Fingerprint,
    pub revision: &'a Fingerprint,
    pub pages: u32,
}

impl<'a> Paper<'a> {
    pub(super) fn of(doc: &'a PreviewDocument) -> Self {
        Self {
            reference: doc.source.reference.as_ref(),
            unowned: true,
            slot: &doc.source.identity,
            revision: &doc.revision,
            pages: doc.pages,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Mark {
    pub quote: String,
    pub note: String,
    pub scanned: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Anchor {
    pub pages: Vec<PreviewSelectionPage>,
    /// The printed page as it was known when the words were marked.
    pub printed: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Highlight {
    pub id: String,
    pub mark: Mark,
    /// None when this PDF is not the one it was made in.
    pub anchor: Option<Anchor>,
}

/// One change, or what takes it back. `seen` is the note it started from: a
/// note written since by another window or app is never lost to it.
#[derive(Clone)]
pub(super) enum Change {
    Add { mark: Mark, anchor: Anchor },
    Note { id: String, note: String, seen: String },
    Delete { id: String, seen: String },
    Restore(Deleted),
}

/// Everything stored for one highlight, for Undo.
#[derive(Clone)]
pub(super) struct Deleted {
    id: String,
    library: Option<String>,
    item: Option<String>,
    slot: String,
    data: Vec<u8>,
    anchors: Vec<(String, Vec<u8>)>,
}

/// One highlight's words and note, or its place. There is no limit on all of
/// a PDF's together: one more would hide the rest, and then none could go.
const MAX_BYTES: usize = 1024 * 1024;

fn valid(mark: &Mark, anchor: &Anchor, count: u32) -> bool {
    !(mark.quote.trim().is_empty() && mark.note.trim().is_empty())
        && !anchor.pages.is_empty()
        && anchor
            .pages
            .iter()
            .all(|p| (1..=count).contains(&p.page) && !p.rects.is_empty() && p.rects.iter().all(|r| r.valid()))
}

fn encoded(value: &impl Serialize) -> Result<Vec<u8>, EngineError> {
    let data = serde_json::to_vec(value).map_err(store::unavailable)?;
    if data.len() > MAX_BYTES {
        return Err(ErrorCode::ResourceLimit.into());
    }
    Ok(data)
}

/// Makes one change and answers the change that takes it back. The same
/// highlight made twice is one, and changes nothing.
pub(super) fn change(settings: &Path, paper: &Paper<'_>, change: Change) -> Result<Option<Change>, EngineError> {
    let mut db = store::LocalLibrary::connect(&crate::settings::library_root(settings)?)?.db;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(store::unavailable)?;
    // A window left open can name a highlight another one deleted.
    let as_seen = |id: &str, seen: &str| -> Result<Mark, EngineError> {
        let found = list(&tx, paper)?.into_iter().find(|highlight| highlight.id == id);
        let mark = found.ok_or(ErrorCode::NotFound)?.mark;
        if mark.note != seen {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::HighlightChanged));
        }
        Ok(mark)
    };
    let back = match change {
        Change::Add { mark, anchor } => {
            if !valid(&mark, &anchor, paper.pages) {
                return Err(ErrorCode::BadInput.into());
            }
            let same = |found: &Highlight| found.mark == mark && found.anchor.as_ref() == Some(&anchor);
            if list(&tx, paper)?.iter().any(same) {
                return Ok(None);
            }
            let (id, seen) = (random_id()?, mark.note.clone());
            let owner = paper.reference.map(|item| owner(&tx, item)).transpose()?;
            let (library, item) = owner.unzip();
            still_kept(&tx, library.as_deref(), item.as_deref())?;
            tx.execute(
                "INSERT INTO highlights VALUES (?1,?2,?3,?4,?5)",
                params![id, library, item, paper.slot.as_str(), encoded(&mark)?],
            )
            .and(tx.execute(
                "INSERT INTO anchors VALUES (?1,?2,?3)",
                params![id, paper.revision.as_str(), encoded(&anchor)?],
            ))
            .map_err(store::unavailable)?;
            Change::Delete { id, seen }
        }
        Change::Note { id, note, seen } => {
            let mut mark = as_seen(&id, &seen)?;
            mark.note.clone_from(&note);
            if mark.quote.trim().is_empty() && mark.note.trim().is_empty() {
                return Err(ErrorCode::BadInput.into());
            }
            tx.execute(
                "UPDATE highlights SET data=?2 WHERE id=?1",
                params![id, encoded(&mark)?],
            )
            .map_err(store::unavailable)?;
            Change::Note {
                id,
                note: seen,
                seen: note,
            }
        }
        Change::Delete { id, seen } => {
            as_seen(&id, &seen)?;
            let mut deleted = tx
                .query_row(
                    "SELECT library, item, slot, data FROM highlights WHERE id=?1",
                    [&id],
                    |row| {
                        Ok(Deleted {
                            id: id.clone(),
                            library: row.get(0)?,
                            item: row.get(1)?,
                            slot: row.get(2)?,
                            data: row.get(3)?,
                            anchors: Vec::new(),
                        })
                    },
                )
                .map_err(store::unavailable)?;
            deleted.anchors = tx
                .prepare("SELECT revision, data FROM anchors WHERE highlight=?1")
                .and_then(|mut rows| rows.query_map([&id], |row| Ok((row.get(0)?, row.get(1)?)))?.collect())
                .map_err(store::unavailable)?;
            tx.execute("DELETE FROM highlights WHERE id=?1", [&id])
                .map_err(store::unavailable)?;
            Change::Restore(deleted)
        }
        Change::Restore(old) => {
            let mark: Mark = serde_json::from_slice(&old.data).map_err(store::unavailable)?;
            // Ibis can have taken up its reference since.
            let (library, item) = match old.library.zip(old.item) {
                Some((library, key)) => {
                    let library = LibraryId::new(&library).map_err(store::unavailable)?;
                    Some(owner(&tx, &ItemRef { library, key })?)
                }
                None => None,
            }
            .unzip();
            still_kept(&tx, library.as_deref(), item.as_deref())?;
            tx.execute(
                "INSERT INTO highlights VALUES (?1,?2,?3,?4,?5)",
                params![old.id, library, item, old.slot, old.data],
            )
            .map_err(store::unavailable)?;
            for (revision, data) in old.anchors {
                tx.execute("INSERT INTO anchors VALUES (?1,?2,?3)", params![old.id, revision, data])
                    .map_err(store::unavailable)?;
            }
            Change::Delete {
                id: old.id,
                seen: mark.note,
            }
        }
    };
    store::commit(tx)?;
    Ok(Some(back))
}

/// The highlights of one PDF, in reading order. Those made in an earlier
/// version of it come last, without a place.
pub(crate) fn read(settings: &Path, paper: &Paper<'_>) -> Result<Vec<Highlight>, EngineError> {
    let Some(db) = store::LocalLibrary::existing(&crate::settings::library_root(settings)?)? else {
        return Ok(Vec::new());
    };
    // Only reading, so an older library file has no table yet.
    if !db.table_exists(None, "highlights").map_err(store::unavailable)? {
        return Ok(Vec::new());
    }
    list(&db, paper)
}

/// The reference as Ibis's own library names it, whichever name the caller
/// has. A command names a reference by its source, and the app by Ibis's ID.
fn owner(db: &Connection, item: &ItemRef) -> Result<(String, String), EngineError> {
    let linked = db
        .query_row(
            "SELECT library.id, item FROM source_links, library WHERE source=?1 AND external=?2",
            params![item.library.as_str(), item.key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(store::unavailable)?;
    Ok(linked.unwrap_or_else(|| (item.library.as_str().to_owned(), item.key.clone())))
}

/// Refuses a highlight for a reference of Ibis's own library that was deleted
/// for good: nobody could find it. Asked in the step that writes it, so no
/// deletion comes between. What another library holds is not known here.
fn still_kept(db: &Connection, library: Option<&str>, item: Option<&str>) -> Result<(), EngineError> {
    let gone = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM library WHERE id=?1) AND NOT EXISTS(SELECT 1 FROM objects WHERE id=?2)",
            params![library, item],
            |row| row.get(0),
        )
        .map_err(store::unavailable)?;
    if gone {
        return Err(ErrorCode::NotFound.into());
    }
    Ok(())
}

fn list(db: &Connection, paper: &Paper<'_>) -> Result<Vec<Highlight>, EngineError> {
    let owner = paper.reference.map(|item| owner(db, item)).transpose()?;
    let merged = match &owner {
        Some((_, item)) => merge::merged_into(db, item)?,
        None => Default::default(),
    };
    let mut stmt = db
        .prepare(
            "SELECT id, library, item, slot, highlights.data, anchors.data FROM highlights
             LEFT JOIN anchors ON highlight=id AND revision=?1
             WHERE anchors.data IS NOT NULL OR slot=?2 ORDER BY id",
        )
        .map_err(store::unavailable)?;
    let mut rows = stmt
        .query([paper.revision.as_str(), paper.slot.as_str()])
        .map_err(store::unavailable)?;
    let mut found = Vec::new();
    while let Some(row) = rows.next().map_err(store::unavailable)? {
        let get = |index| row.get::<_, Option<String>>(index).map_err(store::unavailable);
        let theirs = match (get(1)?.zip(get(2)?), &owner) {
            (None, _) => paper.unowned,
            (Some(_), None) => false,
            (Some((library, item)), Some(owner)) => {
                let as_asked = |asked: &ItemRef| asked.library.as_str() == library && asked.key == item;
                library == owner.0 && merged.contains(&item) || paper.reference.is_some_and(as_asked)
            }
        };
        if !theirs {
            continue;
        }
        let blob = |index| row.get::<_, Option<Vec<u8>>>(index).map_err(store::unavailable);
        let (data, place) = (blob(4)?.unwrap_or_default(), blob(5)?);
        let mark: Mark = serde_json::from_slice(&data).map_err(store::unavailable)?;
        let anchor: Option<Anchor> = place
            .map(|data| serde_json::from_slice(&data).map_err(store::unavailable))
            .transpose()?;
        if anchor.as_ref().is_some_and(|anchor| !valid(&mark, anchor, paper.pages)) {
            return Err(ErrorCode::BadInput.into());
        }
        found.push(Highlight {
            id: get(0)?.unwrap_or_default(),
            mark,
            anchor,
        });
    }
    found.sort_by_key(|highlight| {
        let first = highlight.anchor.as_ref().map(|anchor| &anchor.pages[0]);
        first.map_or((u32::MAX, 0, 0), |first| {
            let PreviewRect { top, left, .. } = first.rects[0];
            (first.page, top, left)
        })
    });
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{merge::Decision, store::LocalLibrary};

    #[test]
    fn two_references_with_one_pdf_keep_their_own_until_they_are_merged() {
        let dir = crate::test_support::scratch().unwrap();
        let settings = dir.path().join("settings.json");
        let mut library = LocalLibrary::open_in(dir.path()).unwrap();
        let mut add = |title: &str| {
            let fields = serde_json::from_value(serde_json::json!({"type":"book","title":title})).unwrap();
            library.add(fields, None, None).unwrap().item
        };
        let (book, chapter) = (add("Tides"), add("Low Water"));
        let digest = |text: &str| Fingerprint::of_bytes(text.as_bytes());
        let (first, second, revision) = (digest("first"), digest("second"), digest("contents"));
        let paper = |reference, slot, unowned| Paper {
            reference,
            unowned,
            slot,
            revision: &revision,
            pages: 3,
        };
        let mark = |paper: &Paper<'_>, quote: &str| {
            let rect = PreviewRect {
                left: 1,
                top: 1,
                right: 9,
                bottom: 9,
            };
            let add = Change::Add {
                mark: Mark {
                    quote: quote.into(),
                    note: String::new(),
                    scanned: false,
                },
                anchor: Anchor {
                    pages: vec![PreviewSelectionPage {
                        page: 2,
                        rects: vec![rect],
                    }],
                    printed: None,
                },
            };
            change(&settings, paper, add).unwrap().unwrap()
        };
        let quotes = |paper: &Paper<'_>| {
            let mut found: Vec<_> = read(&settings, paper)
                .unwrap()
                .into_iter()
                .map(|h| h.mark.quote)
                .collect();
            found.sort();
            found.join(", ")
        };
        mark(&paper(None, &first, true), "loose");
        mark(&paper(Some(&book), &first, false), "book");
        let theirs = paper(Some(&chapter), &second, false);
        mark(&theirs, "chapter");
        assert_eq!(quotes(&theirs), "chapter");
        // Only the person's own window also shows what was marked before.
        assert_eq!(quotes(&paper(Some(&chapter), &second, true)), "chapter, loose");
        assert_eq!(quotes(&paper(None, &second, true)), "loose");

        let mut decide = |target: Option<&ItemRef>| {
            let before = library.review().unwrap();
            library
                .decide(&before, &chapter, Decision::Redirect(target.cloned()))
                .unwrap();
        };
        let kept = paper(Some(&book), &first, false);
        decide(Some(&book));
        assert_eq!(quotes(&kept), "book, chapter");
        decide(None);
        assert_eq!(quotes(&kept), "book");

        // A note that another window wrote since is never lost: not to an
        // older note, not to a deletion and not to Undo of the addition.
        let added = mark(&kept, "shared");
        let shared = || {
            read(&settings, &kept)
                .unwrap()
                .into_iter()
                .find(|h| h.mark.quote == "shared")
        };
        let id = shared().unwrap().id;
        let note = |note: &str, seen: &str| Change::Note {
            id: id.clone(),
            note: note.into(),
            seen: seen.into(),
        };
        change(&settings, &kept, note("theirs", "")).unwrap();
        let undo = change(&settings, &kept, note("theirs, longer", "theirs")).unwrap();
        for late in [
            note("mine", ""),
            Change::Delete {
                id: id.clone(),
                seen: String::new(),
            },
            added,
        ] {
            let refused = change(&settings, &kept, late).err().unwrap();
            assert_eq!(refused.reason, Some(ErrorReason::HighlightChanged));
        }
        change(&settings, &kept, undo.unwrap()).unwrap();
        assert_eq!(shared().unwrap().mark.note, "theirs");
        let deleted = change(
            &settings,
            &kept,
            Change::Delete {
                id: id.clone(),
                seen: "theirs".into(),
            },
        );
        let added = change(&settings, &kept, deleted.unwrap().unwrap()).unwrap();
        change(&settings, &kept, added.unwrap()).unwrap();
        assert!(shared().is_none());

        // However much is marked in one book, all of it shows and can be deleted.
        let long = "Tidal pools ".repeat(30_000);
        for start in ["a", "b", "c", "d"] {
            mark(&kept, &format!("{start} {long}"));
        }
        let all = read(&settings, &kept).unwrap();
        assert_eq!(all.len(), 5);
        for found in all.into_iter().filter(|found| found.mark.quote.len() > 9) {
            change(
                &settings,
                &kept,
                Change::Delete {
                    id: found.id,
                    seen: found.mark.note,
                },
            )
            .unwrap();
        }
        assert_eq!(quotes(&kept), "book");

        // Deleting the reference for good takes its highlights with it, and
        // neither Undo nor a window still open on it brings one back.
        let highlight = read(&settings, &theirs).unwrap().remove(0);
        let delete = Change::Delete {
            id: highlight.id.clone(),
            seen: String::new(),
        };
        let undo = change(&settings, &theirs, delete).unwrap().unwrap();
        let db = LocalLibrary::open_in(dir.path()).unwrap().db;
        db.execute("DELETE FROM objects WHERE id=?1", [&chapter.key]).unwrap();
        let again = Change::Add {
            mark: highlight.mark,
            anchor: highlight.anchor.unwrap(),
        };
        for late in [undo, again] {
            assert_eq!(
                change(&settings, &theirs, late).err().unwrap().code,
                ErrorCode::NotFound
            );
        }
        assert_eq!(quotes(&theirs), "");
        let places = "SELECT count(*) FROM anchors";
        assert_eq!(db.query_row(places, [], |row| row.get::<_, u32>(0)), Ok(2));
    }
}
