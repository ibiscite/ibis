//! Query only the private cached database.
use super::{
    ClosedAttachment, ClosedError, ClosedItem, ClosedLibrary, ClosedSnapshot, ClosedWarning, Control, IndexedCounts,
    RawCreator, RawItem, SourceMetadata, StoredValue, ZoteroTable,
};
use crate::zotero_local::{CollectionData, Highlight, live::timestamp};
use ibis_core::source::IdentityClaims;
use ibis_core::zotero::Library;
use rusqlite::config::DbConfig;
use rusqlite::limits::Limit;
use rusqlite::{Connection, OptionalExtension, Row};
use std::cell::Cell;
use std::collections::BTreeMap;

// Verified against Zotero 10.0.9; see crates/ibis-sources/fixtures/zotero/closed/README.md.
const TESTED_SCHEMA: i64 = 131;

const MAX_ITEMS: usize = 1_000_000;
const MAX_VALUE: usize = 256 * 1024;
const MAX_FIELDS: usize = 256;
const MAX_CREATORS: usize = 4096;
// Retained strings plus conservative container overhead. Separate from the
// source-file cap: allow room for a 512MiB live payload's allocation overhead.
const MAX_RETAINED_BYTES: usize = 1024 * 1024 * 1024;
// Global work ceiling for rows returned by the queries.
const MAX_ROWS: usize = MAX_ITEMS * 64;

enum Membership {
    Included(ClosedLibrary),
    Excluded,
    Invalid,
}

pub(super) fn read(
    source: &super::source::Source,
    control: &Control,
    selection: Option<&[Library]>,
) -> Result<ClosedSnapshot, ClosedError> {
    let (db, version) = database(source, control)?;
    for &(table, fields) in TABLES {
        validate_table(&db, table.name(), fields).map_err(|error| match error {
            ClosedError::Damaged if version > TESTED_SCHEMA => ClosedError::TooNew { table },
            error => error,
        })?;
    }
    let settings = validate_table(&db, "settings", &["setting", "key", "value"]).is_ok();
    let owner = owner(&db, settings)?;
    let budget = Budget {
        text: Cell::new(MAX_RETAINED_BYTES),
        rows: Cell::new(MAX_ROWS),
        exceeded: Cell::new(false),
    };
    let mut libraries = BTreeMap::new();
    each(&db, READ_SQL[0], &budget, |r| {
        let id: i64 = r.get(0)?;
        let kind = budget.text(r, 1)?;
        let group_id: Option<i64> = r.get(2)?;
        // A name is only shown: never let one spoil a readable library.
        let name = String::from_utf8_lossy(r.get_ref(3)?.as_bytes().unwrap_or_default()).into_owned();
        if id < 1
            || (kind == "group" && group_id.is_none_or(|id| id < 1))
            || (kind == "user" && group_id.is_some())
            || libraries.len() >= 4096
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let membership = match kind.as_str() {
            "user" | "group" => Membership::Included(ClosedLibrary {
                library_id: id,
                group_id,
                name,
                items: Vec::new(),
                collections: BTreeMap::new(),
            }),
            "feed" => Membership::Excluded,
            _ => Membership::Invalid,
        };
        if libraries.insert(id, membership).is_some() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    })?;
    // Build the filter from validated SQLite integer IDs. Keep every library
    // descriptor so the picker can still offer the other groups.
    let library_ids = match selection {
        Some(picked) => picked
            .iter()
            .filter_map(|picked| {
                let group_id = match picked {
                    Library::User => None,
                    Library::Group(group) => Some(i64::try_from(*group).ok()?),
                };
                libraries.values().find_map(|membership| match membership {
                    Membership::Included(library) if library.group_id == group_id => {
                        Some(library.library_id.to_string())
                    }
                    _ => None,
                })
            })
            .collect::<Vec<_>>()
            .join(","),
        None => "SELECT libraryID FROM libraries WHERE type IN ('user','group')".to_owned(),
    };
    let mut items = BTreeMap::<i64, ClosedItem>::new();
    let mut warnings = if version > TESTED_SCHEMA {
        vec![ClosedWarning::NewerThanTested]
    } else {
        Vec::new()
    };
    let mut identities = IdentityClaims::default();
    let item_sql = match selection {
        Some(_) => format!("{} WHERE I.libraryID IN ({library_ids})", READ_SQL[1]),
        None => READ_SQL[1].to_owned(),
    };
    each(&db, &item_sql, &budget, |r| {
        let id: i64 = r.get(0)?;
        let library: i64 = r.get(1)?;
        match libraries.get(&library).unwrap_or(&Membership::Invalid) {
            Membership::Included(_) => (),
            Membership::Excluded => return Ok(()),
            Membership::Invalid => return Err(rusqlite::Error::InvalidQuery),
        }
        let key = budget.text(r, 2)?;
        identities.claim((library, key.clone()), ());
        if id < 1
            || key.is_empty()
            || key.len() > 128
            || key.chars().any(|c| c.is_whitespace() || c.is_control())
            || !identities.is_unique(&(library, key.clone()))
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if r.get::<_, bool>(7)? {
            return Ok(());
        }
        let item_type = budget.text(r, 4)?;
        if matches!(item_type.as_str(), "note" | "attachment" | "annotation") {
            return Ok(());
        }
        if item_type.is_empty() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if items.len() >= MAX_ITEMS {
            return budget.limit();
        }
        let item = ClosedItem {
            data: RawItem {
                key,
                item_type,
                ..RawItem::default()
            },
            metadata: SourceMetadata {
                item_id: id,
                library_id: library,
                version: r.get(3)?,
                date_added: budget.text(r, 5)?,
                date_modified: budget.text(r, 6)?,
                stored_fields: BTreeMap::new(),
                stored_values: BTreeMap::new(),
            },
        };
        if items.insert(id, item).is_some() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    })?;
    each(&db, &READ_SQL[2].replace("{library_ids}", &library_ids), &budget, |r| {
        let id = r.get(0)?;
        if !items.contains_key(&id) || byte_len(r, 4)? > MAX_VALUE {
            budget.discard(r, &[1], &[4])?;
            skip_item(&mut items, id, &mut warnings, &budget)?;
            return Ok(());
        }
        let Some(item) = items.get_mut(&id) else {
            return Ok(());
        };
        if item.data.fields.len()
            + item
                .metadata
                .stored_values
                .values()
                .filter(|v| matches!(v, StoredValue::Null))
                .count()
            >= MAX_FIELDS
        {
            budget.discard(r, &[1], &[4])?;
            skip_item(&mut items, id, &mut warnings, &budget)?;
            return Ok(());
        }
        let field = budget.text(r, 1)?;
        if item.data.fields.contains_key(&field) || item.metadata.stored_values.contains_key(&field) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if r.get::<_, Option<i64>>(3)?.is_none() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let (stored, original) = budget.value(r, 2)?;
        if let Some(original) = original {
            budget.charge(field.len().saturating_add(128))?;
            item.metadata.stored_values.insert(field.clone(), original);
        }
        let Some(stored) = stored else {
            return Ok(());
        };
        // Metadata cannot overwrite mapper envelope fields through flattening.
        if field.is_empty() || ["key", "itemType", "creators", "better_bibtex_keys"].contains(&field.as_str()) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let decoded = if date_field(&item.data.item_type, &field) {
            multipart(&stored)
        } else {
            &stored
        };
        let typed = if decoded != stored {
            // Only changed text needs a second retained string. Unchanged
            // source text is already preserved by the neutral mapper input.
            budget.charge(decoded.len().saturating_add(field.len()).saturating_add(128))?;
            let typed = decoded.to_owned();
            item.metadata.stored_fields.insert(field.clone(), stored);
            typed
        } else {
            stored
        };
        item.data.fields.insert(field, typed);
        Ok(())
    })?;
    let mut creators = BTreeMap::<i64, BTreeMap<i64, RawCreator>>::new();
    each(&db, &READ_SQL[3].replace("{library_ids}", &library_ids), &budget, |r| {
        let id = r.get(0)?;
        if !items.contains_key(&id) {
            budget.discard(r, &[1], &[6, 7])?;
            return Ok(());
        }
        let index: i64 = r.get(5)?;
        if creators.get(&id).is_some_and(|ordered| ordered.len() >= MAX_CREATORS)
            || index >= MAX_CREATORS as i64
            || byte_len(r, 6)? > MAX_VALUE
            || byte_len(r, 7)? > MAX_VALUE
        {
            budget.discard(r, &[1], &[6, 7])?;
            skip_item(&mut items, id, &mut warnings, &budget)?;
            creators.remove(&id);
            return Ok(());
        }
        let creator_type = budget.text(r, 1)?;
        let first = budget.text(r, 2)?;
        let last = budget.text(r, 3)?;
        let mode: i64 = r.get(4)?;
        if ![0, 1].contains(&mode) || index < 0 || creator_type.is_empty() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        budget.charge(256)?;
        let creator = if mode == 1 {
            RawCreator {
                creator_type,
                name: last,
                field_mode: 1,
                ..RawCreator::default()
            }
        } else {
            RawCreator {
                creator_type,
                first_name: first,
                last_name: last,
                ..RawCreator::default()
            }
        };
        if creators.entry(id).or_default().insert(index, creator).is_some() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    })?;
    each(
        &db,
        &format!(
            "SELECT IT.itemID,T.name FROM items I JOIN itemTags IT USING(itemID) JOIN tags T USING(tagID) WHERE I.libraryID IN ({library_ids}) ORDER BY IT.itemID,T.name"
        ),
        &budget,
        |r| {
            if let Some(item) = items.get_mut(&r.get::<_, i64>(0)?) {
                let name = budget.text(r, 1)?;
                budget.charge(64)?;
                item.data.tags.push(name);
            }
            Ok(())
        },
    )?;
    let collections_sql = COLLECTIONS_SQL.replace("{library_ids}", &library_ids);
    each(&db, &collections_sql, &budget, |r| {
        let Some(Membership::Included(library)) = libraries.get_mut(&r.get::<_, i64>(0)?) else {
            return Ok(());
        };
        let key = budget.text(r, 1)?;
        let name = budget.text(r, 2)?;
        let parent = r
            .get_ref(3)?
            .as_str_or_null()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let parent = parent.map(|_| budget.text(r, 3)).transpose()?;
        budget.charge(128)?;
        if library
            .collections
            .insert(key, CollectionData { name, parent })
            .is_some()
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(())
    })?;
    each(
        &db,
        &format!(
            "SELECT CI.itemID,C.libraryID,C.key FROM items I JOIN collectionItems CI USING(itemID) JOIN collections C ON C.collectionID=CI.collectionID AND C.libraryID=I.libraryID WHERE I.libraryID IN ({library_ids}) ORDER BY CI.itemID,C.key"
        ),
        &budget,
        |r| {
            if let Some(item) = items.get_mut(&r.get::<_, i64>(0)?) {
                let library = r.get::<_, i64>(1)?;
                let key = budget.text(r, 2)?;
                if library == item.metadata.library_id
                    && matches!(libraries.get(&library), Some(Membership::Included(library)) if library.collections.contains_key(&key))
                {
                    budget.charge(64)?;
                    item.data.collections.push(key);
                }
            }
            Ok(())
        },
    )?;
    for (id, mut item) in items {
        if let Some(ordered) = creators.remove(&id) {
            if ordered
                .keys()
                .enumerate()
                .any(|(expected, actual)| expected as i64 != *actual)
            {
                return Err(ClosedError::Damaged);
            }
            item.data.creators = ordered.into_values().collect();
        }
        match libraries.get_mut(&item.metadata.library_id) {
            Some(Membership::Included(library)) => library.items.push(item),
            _ => return Err(ClosedError::Damaged),
        }
    }
    let attachments = attachments(&db, &budget, &library_ids)?;
    let notes = notes(&db, &budget, &library_ids)?;
    let retracted = retracted(&db, &budget, &library_ids)?;
    let highlights = highlights(&db, &budget, &library_ids)?;
    control.check()?;
    Ok(ClosedSnapshot {
        schema_version: version,
        libraries: libraries
            .into_values()
            .filter_map(|membership| match membership {
                Membership::Included(library) => Some(library),
                Membership::Excluded | Membership::Invalid => None,
            })
            .collect(),
        warnings,
        better_bibtex_unknown: false,
        owner,
        attachments,
        notes,
        highlights,
        retracted,
    })
}

/// Items Zotero's retraction check (Retraction Watch data) marked. Optional
/// like attachments: a layout Ibis cannot read gives none, never a failure.
fn retracted(db: &Connection, budget: &Budget, library_ids: &str) -> Result<Vec<(i64, String)>, ClosedError> {
    if validate_table(db, "retractedItems", &["itemID"]).is_err() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    let sql = RETRACTED_SQL.replace("{library_ids}", library_ids);
    let read = each(db, &sql, budget, |r| {
        if found.len() >= MAX_ITEMS {
            return budget.limit();
        }
        budget.charge(160)?;
        found.push((r.get(0)?, r.get(1)?));
        Ok(())
    });
    match read {
        Ok(()) => Ok(found),
        Err(error @ (ClosedError::TimedOut | ClosedError::Cancelled)) => Err(error),
        Err(_) => Ok(Vec::new()),
    }
}

const RETRACTED_SQL: &str = "SELECT I.libraryID,I.key FROM retractedItems R JOIN items I USING(itemID) WHERE I.libraryID IN ({library_ids}) AND typeof(I.key)='text' AND octet_length(I.key)<=128 AND NOT EXISTS(SELECT 1 FROM deletedItems X WHERE X.itemID=I.itemID)";

/// Keep note text in the private read's memory with the attachment inventory.
fn notes(db: &Connection, budget: &Budget, library_ids: &str) -> Result<Vec<super::ClosedNote>, ClosedError> {
    if validate_table(db, "itemNotes", &["itemID", "parentItemID"]).is_err() {
        return Ok(Vec::new());
    }
    let text = if validate_table(db, "itemNotes", &["note"]).is_ok() {
        "CASE WHEN typeof(N.note)='text' AND octet_length(N.note)<=65536 THEN N.note ELSE '' END"
    } else {
        "''"
    };
    let sql = format!(
        "SELECT P.libraryID,P.key,{text} FROM itemNotes N JOIN items I USING(itemID) JOIN items P ON P.itemID=N.parentItemID AND P.libraryID=I.libraryID WHERE I.libraryID IN ({library_ids}) AND typeof(P.key)='text' AND octet_length(P.key)<=128 AND NOT EXISTS(SELECT 1 FROM deletedItems X WHERE X.itemID=N.itemID OR X.itemID=P.itemID)"
    );
    let mut notes = Vec::new();
    each(db, &sql, budget, |row| {
        if notes.len() >= MAX_ITEMS {
            return budget.limit();
        }
        let parent: String = row.get(1)?;
        let text = budget.text(row, 2)?;
        budget.charge(parent.len().saturating_add(32))?;
        notes.push(super::ClosedNote {
            library_id: row.get(0)?,
            parent,
            text,
        });
        Ok(())
    })?;
    Ok(notes)
}

fn highlights(
    db: &Connection,
    budget: &Budget,
    library_ids: &str,
) -> Result<Option<Vec<super::ClosedHighlight>>, ClosedError> {
    use crate::zotero_local::{AnnotationKind, HighlightText, MAX_ANNOTATION_BYTES};
    for (table, columns) in [
        (
            "itemAnnotations",
            &[
                "itemID",
                "parentItemID",
                "type",
                "text",
                "comment",
                "pageLabel",
                "sortIndex",
            ][..],
        ),
        ("itemAttachments", &["itemID", "parentItemID"][..]),
    ] {
        if validate_table(db, table, columns).is_err() {
            return Ok(None);
        }
    }
    let sql = format!(
        "SELECT I.libraryID,P.key,F.key,I.key,N.type,
            CASE WHEN octet_length(N.text)>{MAX_ANNOTATION_BYTES} THEN NULL ELSE coalesce(N.text,'') END,
            CASE WHEN octet_length(N.comment)>{MAX_ANNOTATION_BYTES} THEN NULL ELSE coalesce(N.comment,'') END,
            coalesce(N.pageLabel,'')
         FROM itemAnnotations N
         JOIN items I ON I.itemID=N.itemID
         JOIN itemAttachments A ON A.itemID=N.parentItemID
         JOIN items F ON F.itemID=A.itemID AND F.libraryID=I.libraryID
         JOIN items P ON P.itemID=A.parentItemID AND P.libraryID=I.libraryID
         WHERE I.libraryID IN ({library_ids}) AND N.type IN (1,5)
           AND NOT EXISTS(SELECT 1 FROM deletedItems X WHERE X.itemID IN (I.itemID,F.itemID,P.itemID))
         ORDER BY I.libraryID,P.key,F.key,N.sortIndex,I.key"
    );
    let mut found = Vec::new();
    // A failed optional read must leave the remaining allowance intact.
    let remaining = budget;
    let budget = remaining.clone();
    let read = each(db, &sql, &budget, |row| {
        if found.len() >= MAX_ITEMS {
            return budget.limit();
        }
        let field = |i: usize| row.get_ref(i)?.as_str().map_err(rusqlite::Error::from);
        let parent = budget.text(row, 1)?;
        if let Some(mark) = HighlightText::new(
            field(2)?,
            field(3)?,
            AnnotationKind::from_number(row.get(4)?),
            row.get_ref(5)?.as_str_or_null()?,
            row.get_ref(6)?.as_str_or_null()?,
            field(7)?,
        ) {
            budget.charge(
                mark.attachment.len()
                    + mark.key.len()
                    + mark.text.len()
                    + mark.comment.len()
                    + mark.page_label.as_ref().map_or(0, String::len)
                    + 160,
            )?;
            found.push((row.get(0)?, parent, mark));
        }
        Ok(())
    });
    match read {
        Ok(()) => {
            remaining.text.set(budget.text.get());
            remaining.rows.set(budget.rows.get());
            Ok(Some(found))
        }
        Err(error @ (ClosedError::TimedOut | ClosedError::Cancelled)) => Err(error),
        Err(_) => Ok(None),
    }
}

fn database(source: &super::source::Source, control: &Control) -> Result<(Connection, i64), ClosedError> {
    control.check()?;
    let mut db = source.connect().map_err(failure)?;
    configure(&mut db, control)?;
    validate_table(&db, "version", &["schema", "version"])?;
    let version: i64 = db
        .query_row("SELECT version FROM version WHERE schema='userdata'", [], |r| r.get(0))
        .map_err(failure)?;
    // Zotero 10.0 first shipped with userdata schema 129.
    if version < 129 {
        return Err(ClosedError::TooOld);
    }
    Ok((db, version))
}

/// The reader annotations on the attachments of item `parent` in `library`,
/// in each attachment's reading order.
pub(super) fn annotations(
    source: &super::source::Source,
    library: Library,
    parent: &str,
    control: &Control,
) -> Result<Vec<crate::zotero_local::ItemAnnotation>, ClosedError> {
    use crate::zotero_local::{AnnotationKind, ItemAnnotation, MAX_ANNOTATIONS};
    let group = match library {
        Library::User => 0,
        Library::Group(id) => i64::try_from(id)
            .ok()
            .filter(|id| *id > 0)
            .ok_or(ClosedError::NotFound)?,
    };
    let (db, _) = database(source, control)?;
    for (table, columns) in [
        (
            "itemAnnotations",
            &[
                "itemID",
                "parentItemID",
                "type",
                "text",
                "comment",
                "color",
                "pageLabel",
                "sortIndex",
                "position",
            ][..],
        ),
        ("itemAttachments", &["itemID", "parentItemID"][..]),
        ("items", &["itemID", "libraryID", "key"][..]),
        ("libraries", &["libraryID", "type"][..]),
        ("groups", &["libraryID", "groupID"][..]),
        ("deletedItems", &["itemID"][..]),
    ] {
        validate_table(&db, table, columns)?;
    }
    let mut statement = db
        .prepare(&format!(
            "SELECT I.key,F.key,N.type,
                CASE WHEN octet_length(N.text)<=16384 THEN N.text END,
                CASE WHEN octet_length(N.comment)<=16384 THEN N.comment END,
                CASE WHEN octet_length(N.pageLabel)<=255 THEN N.pageLabel END,
                CASE WHEN octet_length(N.color)<=16 THEN N.color END,
                CASE WHEN octet_length(N.position)<=16384 THEN N.position END
         FROM itemAnnotations N
         JOIN items I ON I.itemID=N.itemID
         JOIN itemAttachments A ON A.itemID=N.parentItemID
         JOIN items F ON F.itemID=A.itemID AND F.libraryID=I.libraryID
         JOIN items P ON P.itemID=A.parentItemID AND P.libraryID=I.libraryID
         JOIN libraries L ON L.libraryID=I.libraryID
         LEFT JOIN groups G ON G.libraryID=L.libraryID
         WHERE P.key=?1 AND typeof(N.type)='integer' AND N.type IN (1,2,5,6)
           AND (CASE WHEN L.type='user' AND G.groupID IS NULL THEN 0
                     WHEN L.type='group' AND G.groupID>0 THEN G.groupID END)=?2
           AND typeof(I.key)='text' AND typeof(F.key)='text'
           AND NOT EXISTS(SELECT 1 FROM deletedItems D WHERE D.itemID IN (I.itemID,A.itemID,P.itemID))
         ORDER BY F.key,N.sortIndex,I.key LIMIT {}",
            MAX_ANNOTATIONS
        ))
        .map_err(failure)?;
    let rows = statement
        .query_map(rusqlite::params![parent, group], |row| {
            let text = |column: usize| row.get::<_, Option<String>>(column);
            Ok(AnnotationKind::from_number(row.get(2)?).and_then(|kind| {
                ItemAnnotation::new(
                    &text(0).ok()??,
                    &text(1).ok()??,
                    kind,
                    text(3).ok()?.as_deref(),
                    text(4).ok()?.as_deref(),
                    text(5).ok()?.as_deref(),
                    text(6).ok()?.as_deref(),
                    text(7).ok()?.as_deref(),
                )
            }))
        })
        .map_err(failure)?;
    let mut found = Vec::new();
    for row in rows {
        control.check()?;
        found.extend(row.map_err(failure)?);
    }
    Ok(found)
}

pub(super) fn newest_highlight(
    source: &super::source::Source,
    libraries: &[Library],
    control: &Control,
) -> Result<Option<(Library, Highlight)>, ClosedError> {
    let ids: Vec<_> = libraries
        .iter()
        .filter_map(|library| match library {
            Library::User => Some(0),
            Library::Group(id) => i64::try_from(*id).ok().filter(|id| *id > 0),
        })
        .collect();
    if ids.is_empty() {
        return Ok(None);
    }
    let placeholders = vec!["?"; ids.len()].join(",");
    let (db, _) = database(source, control)?;
    for (table, columns) in [
        (
            "itemAnnotations",
            &["itemID", "parentItemID", "type", "text", "pageLabel"][..],
        ),
        ("itemAttachments", &["itemID", "parentItemID", "contentType"][..]),
        ("items", &["itemID", "libraryID", "key", "dateModified"][..]),
        ("libraries", &["libraryID", "type"][..]),
        ("groups", &["libraryID", "groupID"][..]),
        ("deletedItems", &["itemID"][..]),
    ] {
        validate_table(&db, table, columns)?;
    }
    // Zotero's integer annotation types are highlight (1) and underline (5).
    db.query_row(
        &format!(
            "SELECT L.type,G.groupID,P.key,
                CASE WHEN octet_length(N.pageLabel)<=255 THEN N.pageLabel END,
                N.text, I.dateModified
         FROM itemAnnotations N
         JOIN items I ON I.itemID=N.itemID
         JOIN itemAttachments A ON A.itemID=N.parentItemID
         JOIN items F ON F.itemID=A.itemID AND F.libraryID=I.libraryID
         JOIN items P ON P.itemID=A.parentItemID AND P.libraryID=I.libraryID
         JOIN libraries L ON L.libraryID=I.libraryID
         LEFT JOIN groups G ON G.libraryID=L.libraryID
         WHERE typeof(N.type)='integer' AND N.type IN (1,5) AND A.contentType='application/pdf'
           AND (CASE WHEN L.type='user' AND G.groupID IS NULL THEN 0
                     WHEN L.type='group' AND G.groupID>0 THEN G.groupID END) IN ({placeholders})
           AND octet_length(P.key)=8 AND octet_length(I.dateModified)=19
           AND NOT EXISTS(SELECT 1 FROM deletedItems D WHERE D.itemID IN (I.itemID,A.itemID,P.itemID))
         ORDER BY I.dateModified DESC, I.itemID DESC LIMIT 1"
        ),
        rusqlite::params_from_iter(ids),
        |row| {
            let library = match (row.get::<_, String>(0)?.as_str(), row.get::<_, Option<i64>>(1)?) {
                ("user", None) => Library::User,
                ("group", Some(id)) if id > 0 => Library::Group(id as u64),
                _ => return Ok(None),
            };
            let key: String = row.get(2)?;
            let page: Option<String> = row.get(3)?;
            let text: Option<String> = row.get(4)?;
            let date: String = row.get(5)?;
            Ok((|| {
                let (day, time) = date.split_once(' ')?;
                let modified = timestamp(&format!("{day}T{time}Z"))?;
                let highlight = Highlight::new(&key, page.as_deref(), text.as_deref()?, modified)?;
                Some((library, highlight))
            })())
        },
    )
    .optional()
    .map(Option::flatten)
    .map_err(failure)
}

/// Attachments and Zotero's record of what it indexed. They
/// are optional: a layout Ibis cannot read gives `None`, never a failed read.
fn attachments(
    db: &Connection,
    budget: &Budget,
    library_ids: &str,
) -> Result<Option<Vec<ClosedAttachment>>, ClosedError> {
    if validate_table(
        db,
        "itemAttachments",
        &["itemID", "parentItemID", "linkMode", "contentType", "path", "lastRead"],
    )
    .is_err()
        || validate_table(
            db,
            "fulltextItems",
            &[
                "itemID",
                "indexedPages",
                "totalPages",
                "indexedChars",
                "totalChars",
                "version",
            ],
        )
        .is_err()
    {
        return Ok(None);
    }
    let mut found = Vec::new();
    let sql = ATTACHMENTS_SQL.replace("{library_ids}", library_ids);
    let read = each(db, &sql, budget, |r| {
        if found.len() >= MAX_ITEMS {
            return budget.limit();
        }
        let text = |column: usize| -> rusqlite::Result<String> {
            let value = r.get::<_, Option<String>>(column)?.unwrap_or_default();
            budget.charge(value.len().saturating_add(128))?;
            Ok(value)
        };
        let count = |column: usize| -> rusqlite::Result<Option<u32>> {
            Ok(r.get::<_, Option<i64>>(column)?
                .and_then(|count| u32::try_from(count).ok()))
        };
        found.push(ClosedAttachment {
            revision: ibis_core::contract::Fingerprint::of_bytes(
                &serde_json::to_vec(&(
                    r.get::<_, Option<i64>>(9)?,
                    text(10)?,
                    r.get::<_, Option<i64>>(11)?,
                    r.get::<_, Option<i64>>(12)?,
                    r.get::<_, Option<i64>>(13)?,
                ))
                .map_err(|_| rusqlite::Error::InvalidQuery)?,
            ),
            library_id: r.get(0)?,
            parent: text(1)?,
            key: text(2)?,
            content_type: text(3)?,
            // Zotero's LINK_MODE_LINKED_URL.
            link_only: r.get::<_, Option<i64>>(4)? == Some(3),
            indexed: r.get::<_, bool>(5)?.then_some(IndexedCounts {
                indexed_pages: count(6)?,
                total_pages: count(7)?,
            }),
            title: text(8)?,
            path: text(14)?,
            last_read: r.get::<_, Option<i64>>(15).ok().flatten().filter(|time| *time > 0),
        });
        Ok(())
    });
    match read {
        Ok(()) => Ok(Some(found)),
        Err(error @ (ClosedError::TimedOut | ClosedError::Cancelled)) => Err(error),
        Err(_) => Ok(None),
    }
}

const ATTACHMENTS_SQL: &str = "SELECT I.libraryID,P.key,I.key,CASE WHEN typeof(A.contentType)='text' AND octet_length(A.contentType)<=255 THEN A.contentType ELSE '' END,A.linkMode,F.itemID IS NOT NULL,F.indexedPages,F.totalPages,(SELECT CASE WHEN typeof(V.value)='text' AND octet_length(V.value)<=1024 THEN V.value ELSE '' END FROM itemData D JOIN fieldsCombined C USING(fieldID) JOIN itemDataValues V USING(valueID) WHERE D.itemID=A.itemID AND C.fieldName='title' LIMIT 1),I.version,CASE WHEN typeof(I.dateModified)='text' AND octet_length(I.dateModified)<=64 THEN I.dateModified ELSE '' END,F.indexedChars,F.totalChars,F.version,CASE WHEN typeof(A.path)='text' AND octet_length(A.path)<=4096 THEN A.path ELSE '' END,A.lastRead FROM itemAttachments A JOIN items I USING(itemID) JOIN items P ON P.itemID=A.parentItemID AND P.libraryID=I.libraryID LEFT JOIN fulltextItems F ON F.itemID=A.itemID WHERE I.libraryID IN ({library_ids}) AND typeof(P.key)='text' AND typeof(I.key)='text' AND octet_length(P.key)<=128 AND octet_length(I.key)<=128 AND NOT EXISTS(SELECT 1 FROM deletedItems X WHERE X.itemID=A.itemID)";

/// Who the local API would say owns the personal library: it reads the owner
/// from the first top-level item, which a trashed item, a child note or
/// attachment and an annotation are not, and gives 0 without one. Zotero
/// stores the signed-in account's user ID as an integer setting.
fn owner(db: &Connection, settings: bool) -> Result<u64, ClosedError> {
    let top_level: bool = db.query_row(OWNER_SQL, [], |r| r.get(0)).map_err(failure)?;
    if !top_level || !settings {
        return Ok(0);
    }
    let user = db
        .query_row(
            "SELECT value FROM settings WHERE setting='account' AND key='userID'",
            [],
            |r| Ok(u64::try_from(r.get::<_, i64>(0)?).unwrap_or_default()),
        )
        .unwrap_or_default();
    Ok(user)
}

fn skip_item(
    items: &mut BTreeMap<i64, ClosedItem>,
    id: i64,
    warnings: &mut Vec<ClosedWarning>,
    budget: &Budget,
) -> rusqlite::Result<()> {
    if let Some(item) = items.remove(&id) {
        budget.charge(128)?;
        warnings.push(ClosedWarning::ItemTooLarge {
            library_id: item.metadata.library_id,
            key: item.data.key,
        });
    }
    Ok(())
}

fn byte_len(row: &Row<'_>, column: usize) -> rusqlite::Result<usize> {
    usize::try_from(row.get::<_, Option<i64>>(column)?.unwrap_or_default()).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn configure(db: &mut Connection, control: &Control) -> Result<(), ClosedError> {
    for (config, enabled) in [
        (DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true),
        (DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false),
        (DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false),
        (DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false),
    ] {
        db.set_db_config(config, enabled).map_err(failure)?;
    }
    for (limit, value) in [
        (Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE as i32),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, 65536),
        (Limit::SQLITE_LIMIT_COLUMN, 256),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 64),
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_VDBE_OP, 100000),
        (Limit::SQLITE_LIMIT_SCHEMA, 1024),
        (Limit::SQLITE_LIMIT_PARSER_DEPTH, 100),
        (Limit::SQLITE_LIMIT_TRIGGER_STEPS, 256),
    ] {
        db.set_limit(limit, value).map_err(failure)?;
    }
    let progress = control.clone();
    db.progress_handler(10000, Some(move || progress.check().is_err()))
        .map_err(failure)?;
    db.execute_batch(
        "PRAGMA temp_store=MEMORY; PRAGMA cache_size=-2048; PRAGMA query_only=ON; PRAGMA automatic_index=OFF;",
    )
    .map_err(failure)?;
    Ok(())
}

const READ_SQL: [&str; 4] = [
    "SELECT L.libraryID,L.type,G.groupID,CASE WHEN typeof(G.name)='text' AND octet_length(G.name)<=1024 THEN G.name ELSE '' END FROM libraries L LEFT JOIN groups G USING(libraryID)",
    "SELECT I.itemID,I.libraryID,I.key,I.version,T.typeName,I.dateAdded,I.dateModified,EXISTS(SELECT 1 FROM deletedItems D WHERE D.itemID=I.itemID) FROM items I LEFT JOIN itemTypesCombined T USING(itemTypeID)",
    "SELECT D.itemID,F.fieldName,CASE WHEN octet_length(V.value)>:max_value THEN NULL ELSE V.value END,V.valueID,octet_length(V.value) FROM items I JOIN itemTypesCombined T USING(itemTypeID) JOIN itemData D USING(itemID) LEFT JOIN fieldsCombined F USING(fieldID) LEFT JOIN itemDataValues V USING(valueID) WHERE I.libraryID IN ({library_ids}) AND T.typeName NOT IN ('note','attachment','annotation') AND NOT EXISTS(SELECT 1 FROM deletedItems X WHERE X.itemID=I.itemID)",
    "SELECT IC.itemID,CT.creatorType,CASE WHEN octet_length(C.firstName)>:max_value THEN NULL ELSE C.firstName END,CASE WHEN octet_length(C.lastName)>:max_value THEN NULL ELSE C.lastName END,C.fieldMode,IC.orderIndex,octet_length(C.firstName),octet_length(C.lastName) FROM items I JOIN itemTypesCombined T USING(itemTypeID) JOIN itemCreators IC USING(itemID) LEFT JOIN creators C USING(creatorID) LEFT JOIN creatorTypes CT USING(creatorTypeID) WHERE I.libraryID IN ({library_ids}) AND T.typeName NOT IN ('note','attachment','annotation') AND NOT EXISTS(SELECT 1 FROM deletedItems X WHERE X.itemID=I.itemID)",
];

const OWNER_SQL: &str = "SELECT EXISTS(SELECT 1 FROM items I JOIN libraries L USING(libraryID) LEFT JOIN itemTypesCombined T USING(itemTypeID) WHERE L.type='user' AND T.typeName IS NOT 'annotation' AND NOT EXISTS(SELECT 1 FROM deletedItems D WHERE D.itemID=I.itemID) AND NOT EXISTS(SELECT 1 FROM itemNotes N WHERE N.itemID=I.itemID AND N.parentItemID IS NOT NULL) AND NOT EXISTS(SELECT 1 FROM itemAttachments A WHERE A.itemID=I.itemID AND A.parentItemID IS NOT NULL))";

// The local API walks from the roots and leaves out trashed subtrees.
const COLLECTIONS_SQL: &str = "
    WITH RECURSIVE visible(id,library,key,name,parent) AS (
        SELECT collectionID,libraryID,key,collectionName,NULL
        FROM collections C
        WHERE libraryID IN ({library_ids}) AND parentCollectionID IS NULL
          AND NOT EXISTS (SELECT 1 FROM deletedCollections D WHERE D.collectionID=C.collectionID)
        UNION ALL
        SELECT C.collectionID,C.libraryID,C.key,C.collectionName,P.key
        FROM collections C JOIN visible P ON C.parentCollectionID=P.id AND C.libraryID=P.library
        WHERE NOT EXISTS (SELECT 1 FROM deletedCollections D WHERE D.collectionID=C.collectionID)
    ) SELECT library,key,name,parent FROM visible";

const TABLES: &[(ZoteroTable, &[&str])] = &[
    (ZoteroTable::Libraries, &["libraryID", "type"]),
    (ZoteroTable::Groups, &["groupID", "libraryID", "name"]),
    (
        ZoteroTable::Items,
        &[
            "itemID",
            "libraryID",
            "key",
            "version",
            "itemTypeID",
            "dateAdded",
            "dateModified",
        ],
    ),
    (ZoteroTable::ItemTypesCombined, &["itemTypeID", "typeName"]),
    (ZoteroTable::FieldsCombined, &["fieldID", "fieldName"]),
    (ZoteroTable::ItemData, &["itemID", "fieldID", "valueID"]),
    (ZoteroTable::ItemDataValues, &["valueID", "value"]),
    (
        ZoteroTable::Creators,
        &["creatorID", "firstName", "lastName", "fieldMode"],
    ),
    (ZoteroTable::CreatorTypes, &["creatorTypeID", "creatorType"]),
    (
        ZoteroTable::ItemCreators,
        &["itemID", "creatorID", "creatorTypeID", "orderIndex"],
    ),
    (ZoteroTable::DeletedItems, &["itemID"]),
    (ZoteroTable::ItemNotes, &["itemID", "parentItemID"]),
    (ZoteroTable::ItemAttachments, &["itemID", "parentItemID"]),
    (ZoteroTable::Tags, &["tagID", "name"]),
    (ZoteroTable::ItemTags, &["itemID", "tagID"]),
    (
        ZoteroTable::Collections,
        &[
            "collectionID",
            "libraryID",
            "key",
            "collectionName",
            "parentCollectionID",
        ],
    ),
    (ZoteroTable::CollectionItems, &["collectionID", "itemID"]),
    (ZoteroTable::DeletedCollections, &["collectionID"]),
];
fn validate_table(db: &Connection, name: &str, columns: &[&str]) -> Result<(), ClosedError> {
    let sql: String = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name=?1 AND rootpage>0",
            [name],
            |r| r.get(0),
        )
        .map_err(|_| ClosedError::Damaged)?;
    if sql.len() > 65536 || !sql.trim_start().to_ascii_uppercase().starts_with("CREATE TABLE") {
        return Err(ClosedError::Damaged);
    }
    let mut statement = db
        .prepare("SELECT name,hidden,type,pk FROM pragma_table_xinfo(?1)")
        .map_err(failure)?;
    let names = statement
        .query_map([name], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(failure)?;
    if names.iter().any(|(_, hidden, _, _)| *hidden != 0)
        || columns.iter().any(|column| {
            !names
                .iter()
                .any(|(n, _, ty, _)| n == column && column_shape(name, column, ty))
        })
    {
        return Err(ClosedError::Damaged);
    }
    // These joins must name one row, including when an otherwise empty
    // library would not exercise them. Do not trust a future lookup layout
    // that could silently duplicate or overwrite fields and item types.
    let lookup_id = match name {
        "itemTypesCombined" => Some("itemTypeID"),
        "fieldsCombined" => Some("fieldID"),
        "creatorTypes" => Some("creatorTypeID"),
        "itemDataValues" => Some("valueID"),
        "creators" => Some("creatorID"),
        "collections" => Some("collectionID"),
        "tags" => Some("tagID"),
        _ => None,
    };
    if let Some(id) = lookup_id
        && (names.iter().filter(|(_, _, _, pk)| *pk != 0).count() != 1
            || !names.iter().any(|(n, _, _, pk)| n == id && *pk == 1))
    {
        return Err(ClosedError::Damaged);
    }
    Ok(())
}

fn column_shape(table: &str, column: &str, declared: &str) -> bool {
    // SQLite's declared affinities, in its precedence order. Dates are TEXT
    // in some stored layouts and TIMESTAMP (numeric affinity) in Zotero.
    let ty = declared.to_ascii_uppercase();
    let affinity = if ty.contains("INT") {
        "integer"
    } else if ["CHAR", "CLOB", "TEXT"].iter().any(|part| ty.contains(part)) {
        "text"
    } else if ty.is_empty() || ty.contains("BLOB") {
        "blob"
    } else if ["REAL", "FLOA", "DOUB"].iter().any(|part| ty.contains(part)) {
        "real"
    } else {
        "numeric"
    };
    match column {
        "type" if table == "itemAnnotations" => affinity == "integer",
        // These are intentionally untyped in Zotero. Values are checked
        // again while reading; itemDataValues preserves numeric storage.
        "value" => affinity == "blob",
        "valueID" if table == "itemData" => matches!(affinity, "integer" | "blob"),
        "dateAdded" | "dateModified" => matches!(affinity, "text" | "numeric"),
        "schema" | "type" | "name" | "key" | "typeName" | "fieldName" | "firstName" | "lastName" | "creatorType"
        | "setting" | "contentType" | "path" | "collectionName" | "text" | "pageLabel" | "note" | "comment"
        | "color" | "sortIndex" | "position" => affinity == "text",
        _ => affinity == "integer",
    }
}
fn each(
    db: &Connection,
    sql: &str,
    budget: &Budget,
    mut action: impl FnMut(&Row<'_>) -> rusqlite::Result<()>,
) -> Result<(), ClosedError> {
    let mut statement = db.prepare(sql).map_err(failure)?;
    let count = statement.parameter_count();
    let mut rows = statement
        .query(rusqlite::params_from_iter([MAX_VALUE as i64].into_iter().take(count)))
        .map_err(failure)?;
    while let Some(row) = rows.next().map_err(failure)? {
        budget.row().and_then(|_| action(row)).map_err(|e| {
            if budget.exceeded.get() {
                ClosedError::TooLarge
            } else {
                failure(e)
            }
        })?;
    }
    Ok(())
}
#[derive(Clone)]
struct Budget {
    text: Cell<usize>,
    rows: Cell<usize>,
    exceeded: Cell<bool>,
}
impl Budget {
    // Omitted rows still consume the global work/text allowance. Read their
    // byte lengths without allocating the oversized field or creator strings.
    fn discard(&self, row: &Row<'_>, text: &[usize], lengths: &[usize]) -> rusqlite::Result<()> {
        for &column in text {
            self.charge(row.get_ref(column)?.as_str()?.len().saturating_add(128))?;
        }
        for &column in lengths {
            self.charge(byte_len(row, column)?.saturating_add(128))?;
        }
        Ok(())
    }
    fn limit<T>(&self) -> rusqlite::Result<T> {
        self.exceeded.set(true);
        Err(rusqlite::Error::InvalidQuery)
    }
    fn charge(&self, n: usize) -> rusqlite::Result<()> {
        if let Some(left) = self.text.get().checked_sub(n) {
            self.text.set(left);
            Ok(())
        } else {
            self.limit()
        }
    }
    fn row(&self) -> rusqlite::Result<()> {
        if let Some(left) = self.rows.get().checked_sub(1) {
            self.rows.set(left);
            Ok(())
        } else {
            self.limit()
        }
    }
    fn value(&self, r: &Row<'_>, i: usize) -> rusqlite::Result<(Option<String>, Option<StoredValue>)> {
        use rusqlite::types::ValueRef;
        let (number, original) = match r.get_ref(i)? {
            ValueRef::Text(_) => return self.text(r, i).map(|s| (Some(s), None)),
            ValueRef::Integer(n) => (n as f64, StoredValue::Integer(n)),
            ValueRef::Real(n) => (n, StoredValue::RealBits(n.to_bits())),
            ValueRef::Null => {
                self.charge(128)?;
                return Ok((None, Some(StoredValue::Null)));
            }
            _ => return Err(rusqlite::Error::InvalidQuery),
        };
        let mut formatter = ryu_js::Buffer::new();
        let value = formatter.format(number);
        self.charge(value.len().saturating_add(128))?;
        Ok((Some(value.to_owned()), Some(original)))
    }
    fn text(&self, r: &Row<'_>, i: usize) -> rusqlite::Result<String> {
        let value = r.get_ref(i)?.as_str()?;
        if value.len() > MAX_VALUE {
            return self.limit();
        }
        self.charge(value.len().saturating_add(128))?;
        Ok(value.to_owned())
    }
}
fn failure(error: rusqlite::Error) -> ClosedError {
    match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::TooBig | rusqlite::ErrorCode::OutOfMemory) => ClosedError::TooLarge,
        Some(rusqlite::ErrorCode::OperationInterrupted) => ClosedError::TimedOut,
        _ => ClosedError::Damaged,
    }
}

fn date_field(kind: &str, field: &str) -> bool {
    matches!(field, "date" | "filingDate" | "originalDate")
        || matches!(
            (kind, field),
            ("case", "dateDecided") | ("patent", "issueDate") | ("statute", "dateEnacted")
        )
}
/// Zotero Date.multipartToStr: leave SQL timestamps intact; remove exactly one
/// valid sortable date prefix, retaining the typed text even when empty.
fn multipart(value: &str) -> &str {
    let b = value.as_bytes();
    let digits = |range: std::ops::Range<usize>| b.get(range).is_some_and(|v| v.iter().all(u8::is_ascii_digit));
    if b.len() < 11 || !digits(0..4) || b[4] != b'-' || !digits(5..7) || b[7] != b'-' || !digits(8..10) || b[10] != b' '
    {
        return value;
    }
    let number = |a: usize| (b[a] - b'0') * 10 + (b[a + 1] - b'0');
    if number(5) > 12 || number(8) > 31 {
        return value;
    }
    let timestamp = (b.len() == 16 || b.len() == 19)
        && digits(11..13)
        && b.get(13) == Some(&b':')
        && digits(14..16)
        && number(5) > 0
        && number(8) > 0
        && number(11) <= 23
        && number(14) <= 59
        && (b.len() == 16 || (b.get(16) == Some(&b':') && digits(17..19) && number(17) <= 59));
    if timestamp { value } else { &value[11..] }
}

#[cfg(test)]
#[path = "database_tests.rs"]
mod tests;
