//! The text Zotero indexed for an attachment.
//!
//! Zotero keeps it in `.zotero-ft-cache` in the attachment's storage folder and
//! records how many pages it indexed. While Zotero runs, its local API answers
//! with both at `items/KEY/fulltext`; while it is closed, its database
//! gives the counts and [`crate::zotero_local::closed::read_text_cache`] the file.
//!
//! Zotero's PDF worker (`getFulltext` in zotero/pdf-worker `src/pdf/index.js`)
//! ends every page with a blank line and puts a form feed between pages, then
//! trims the whole text. A trimmed empty first or last page
//! moves every break. So page breaks are trusted only when they separate exactly
//! the number of pages Zotero recorded; otherwise the text has no pages.

use super::{HighlightText, api, valid_key};
use crate::zotero_local::api::{LiveError, Transport};
use ibis_core::contract::Fingerprint;
use ibis_core::zotero::Library;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The most text one attachment may hold for Ibis to read it.
pub const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
/// The most attachments of one item Ibis lists.
pub const MAX_ATTACHMENTS: usize = 50;

/// What Zotero indexed for one attachment.
#[derive(Clone, PartialEq, Eq)]
pub struct Indexed {
    pub revision: Fingerprint,
    pub text: String,
    /// Pages Zotero read, from its first page.
    pub indexed_pages: Option<u32>,
    pub total_pages: Option<u32>,
}
impl std::fmt::Debug for Indexed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Indexed { private }")
    }
}

/// One attachment of an item, as Zotero lists it. Its title is library text.
#[derive(Clone, PartialEq, Eq)]
pub struct Attachment {
    pub revision: Fingerprint,
    pub key: String,
    pub title: String,
    pub content_type: String,
    /// A link to a web page, with no file and no text.
    pub link_only: bool,
    /// Where Zotero keeps the file, as its database writes it: `storage:NAME`
    /// in the attachment's storage folder, or a linked file's path. Empty
    /// when Zotero gives none.
    pub path: String,
    pub(crate) imported: bool,
}
impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Attachment { private }")
    }
}

/// Fixed reasons only: no text, key or path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    Live(LiveError),
    /// Zotero answered, but not as its local API does.
    Malformed,
    TooLarge,
}

/// The pages of `text`, first to last, when its page breaks separate exactly
/// the `indexed` pages Zotero recorded.
pub fn pages(text: &str, indexed: Option<u32>) -> Option<Vec<&str>> {
    let indexed = usize::try_from(indexed?).ok().filter(|count| *count > 0)?;
    let pages: Vec<&str> = text.split('\u{c}').collect();
    (pages.len() == indexed).then_some(pages)
}

fn prefix(library: Library) -> String {
    match library {
        Library::User => "users/0".into(),
        Library::Group(id) => format!("groups/{id}"),
    }
}

/// Child items whose parent should match a holdings filter.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChildKind {
    Pdf,
    Note,
}

/// In API order. Even web links consume a place in the reader's listing.
#[derive(PartialEq, Eq)]
pub(crate) struct SearchAttachment {
    pub parent: String,
    pub key: String,
    pub version: u64,
    pub content_type: String,
    pub path: String,
    pub imported: bool,
    pub listed: bool,
}

/// Parse both the library inventory and the reader's single-item listing alike.
fn location(data: &Value) -> (bool, String) {
    match data["linkMode"].as_str() {
        Some("imported_file" | "imported_url") => match data.get("filename") {
            None => (true, String::new()), // Zotero holds the index in storage but names no file.
            Some(name) => (
                true,
                format!(
                    "storage:{}",
                    name.as_str().filter(|s| s.len() <= 1024).unwrap_or_default()
                ),
            ),
        },
        Some("linked_file") => (
            false,
            data["path"]
                .as_str()
                .filter(|s| s.len() <= 4096 && !s.starts_with("storage:"))
                .unwrap_or_default()
                .to_owned(),
        ),
        _ => (false, String::new()),
    }
}

/// A bounded inventory for one published library. A failed kind is unknown.
#[derive(Default, PartialEq, Eq)]
pub(crate) struct SearchChildren {
    pub revision: Option<(String, u64)>,
    pub highlights: Option<Vec<(String, HighlightText)>>,
    pub pdfs: Option<BTreeSet<String>>,
    pub notes: Option<BTreeSet<String>>,
    pub note_text: Vec<(String, String)>,
    pub attachments: Vec<SearchAttachment>,
    /// Each parent's newest reader time among its attachments, in seconds since 1970.
    pub read: BTreeMap<String, i64>,
}

pub(crate) fn search_children(
    transport: &mut impl Transport,
    library: Library,
    revision: (&str, u64),
    cancelled: &dyn Fn() -> bool,
) -> SearchChildren {
    let mut found = search_attachments(transport, library, revision, cancelled);
    let mut notes = BTreeSet::new();
    let mut note_text = Vec::new();
    if visit_children(transport, library, revision, "note", None, cancelled, |parent, data| {
        notes.insert(parent.to_owned());
        if let Some(note) = data
            .get("note")
            .and_then(Value::as_str)
            .filter(|note| note.len() <= 64 * 1024)
        {
            note_text.push((parent.to_owned(), note.to_owned()));
        }
        Ok(())
    })
    .is_ok()
    {
        found.notes = Some(notes);
        found.note_text = note_text;
    }
    found
}

pub(crate) fn search_attachments(
    transport: &mut impl Transport,
    library: Library,
    revision: (&str, u64),
    cancelled: &dyn Fn() -> bool,
) -> SearchChildren {
    let mut found = SearchChildren::default();
    let mut pdfs = BTreeSet::new();
    let mut attachments = Vec::new();
    let mut read = BTreeMap::new();
    let mut counts = BTreeMap::<String, usize>::new();
    if visit_children(
        transport,
        library,
        revision,
        "attachment",
        None,
        cancelled,
        |parent, data| {
            if pdf(data) {
                pdfs.insert(parent.to_owned());
            }
            if let Some(time) = last_read(data) {
                let newest = read.entry(parent.to_owned()).or_insert(0);
                *newest = (*newest).max(time);
            }
            let count = counts.entry(parent.to_owned()).or_default();
            *count += 1;
            if matches!(
                data.get("linkMode").and_then(Value::as_str),
                Some("imported_file" | "imported_url" | "linked_file")
            ) && let Some(key) = data.get("key").and_then(Value::as_str).filter(|key| valid_key(key))
            {
                let version = data.get("version").and_then(Value::as_u64).unwrap_or_default();
                let (imported, path) = location(data);
                attachments.push(SearchAttachment {
                    parent: parent.to_owned(),
                    key: key.to_owned(),
                    version,
                    content_type: data["contentType"]
                        .as_str()
                        .filter(|s| s.len() <= 1024)
                        .unwrap_or_default()
                        .to_owned(),
                    path,
                    imported,
                    listed: *count <= MAX_ATTACHMENTS,
                });
            }
            Ok(())
        },
    )
    .is_ok()
    {
        found.pdfs = Some(pdfs);
        found.attachments = attachments;
        found.read = read;
        found.revision = Some((revision.0.to_owned(), revision.1));
    }
    found
}

#[derive(Default)]
pub(crate) struct AnnotationList {
    server: String,
    version: u64,
    rows: BTreeMap<String, Arc<Annotation>>,
}

struct Annotation {
    version: u64,
    sort: String,
    highlight: Option<HighlightText>,
}

impl AnnotationList {
    pub(crate) fn is_at(&self, server: &str, version: u64) -> bool {
        self.server == server && self.version == version
    }

    pub(crate) fn join(&self, children: &mut SearchChildren) {
        let parents: BTreeMap<_, _> = children.attachments.iter().map(|a| (&a.key, &a.parent)).collect();
        let mut found: Vec<_> = self
            .rows
            .values()
            .filter_map(|row| {
                let mark = row.highlight.as_ref()?;
                Some((*parents.get(&mark.attachment)?, &row.sort, mark))
            })
            .collect();
        found.sort_unstable_by_key(|&(paper, sort, mark)| (paper, &mark.attachment, sort, &mark.key));
        children.highlights = Some(
            found
                .into_iter()
                .map(|(paper, _, mark)| (paper.clone(), mark.clone()))
                .collect(),
        );
    }
}

pub(crate) fn annotations(
    transport: &mut impl Transport,
    library: Library,
    revision: (&str, u64),
    previous: Option<&AnnotationList>,
    cancelled: &dyn Fn() -> bool,
) -> Result<AnnotationList, LiveError> {
    let mut list = AnnotationList {
        server: revision.0.to_owned(),
        version: revision.1,
        ..Default::default()
    };
    let previous = previous.filter(|old| old.server == revision.0 && old.version <= revision.1);
    let delta = if let Some(old) = previous {
        if cancelled() {
            return Err(LiveError::Cancelled);
        }
        let response = api::request(
            transport,
            library,
            &format!("{}/items?itemType=annotation&format=versions", prefix(library)),
        )?;
        if super::live::metadata(&response)? != revision {
            return Err(LiveError::Changing);
        }
        let total = response
            .header("Total-Results")
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or(LiveError::Incomplete)?;
        if total > MAX_CHILD_ROWS {
            return Err(LiveError::Limit);
        }
        let versions: BTreeMap<String, u64> =
            serde_json::from_slice(&response.body).map_err(|_| LiveError::Incomplete)?;
        if versions.len() != total || !versions.keys().all(|key| valid_key(key)) {
            return Err(LiveError::Incomplete);
        }
        Some((old, versions))
    } else {
        None
    };
    let mut read = |since: Option<u64>, list: &mut AnnotationList| {
        visit_children(
            transport,
            library,
            revision,
            "annotation",
            since,
            cancelled,
            |parent, data| {
                let key = data["key"].as_str().ok_or(LiveError::Incomplete)?;
                let version = data["version"].as_u64().ok_or(LiveError::Incomplete)?;
                let kind = data["annotationType"].as_str().ok_or(LiveError::Incomplete)?;
                let field = |name: &str| match &data[name] {
                    Value::Null => Ok(""),
                    value => value.as_str().ok_or(LiveError::Incomplete),
                };
                let highlight = HighlightText::new(
                    parent,
                    key,
                    super::AnnotationKind::from_name(kind),
                    Some(field("annotationText")?),
                    Some(field("annotationComment")?),
                    field("annotationPageLabel")?,
                    data["dateAdded"].as_str(),
                );
                list.rows.insert(
                    key.to_owned(),
                    Arc::new(Annotation {
                        version,
                        sort: field("annotationSortIndex")?.to_owned(),
                        highlight,
                    }),
                );
                Ok(())
            },
        )
    };
    if let Some((old, versions)) = delta {
        read(Some(old.version), &mut list)?;
        // Restoring a PDF brings back annotations older than the watermark.
        for key in versions.keys() {
            if let Some(row) = old.rows.get(key) {
                list.rows.entry(key.clone()).or_insert_with(|| row.clone());
            }
        }
        if list
            .rows
            .iter()
            .map(|(key, row)| (key, &row.version))
            .eq(versions.iter())
        {
            return Ok(list);
        }
        list.rows.clear();
    }
    read(None, &mut list)?;
    Ok(list)
}

/// An attachment's `lastRead`: seconds since 1970, or a date-time.
fn last_read(data: &Value) -> Option<i64> {
    match data.get("lastRead")? {
        Value::Number(seconds) => seconds.as_i64(),
        Value::String(time) => super::live::timestamp(time),
        _ => None,
    }
    .filter(|time| *time > 0)
}

fn pdf(data: &Value) -> bool {
    data.get("contentType")
        .and_then(Value::as_str)
        .is_some_and(|media| media.eq_ignore_ascii_case("application/pdf"))
}

// Zotero searches and sorts the library again for each page.
const CHILD_PAGE_SIZE: usize = 1_000;
const CHILD_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_CHILD_BYTES: usize = 128 * 1024 * 1024;
const MAX_CHILD_ROWS: usize = 100_000;

fn visit_children(
    transport: &mut impl Transport,
    library: Library,
    revision: (&str, u64),
    item_type: &str,
    since: Option<u64>,
    cancelled: &dyn Fn() -> bool,
    mut visit: impl FnMut(&str, &Value) -> Result<(), LiveError>,
) -> Result<(), LiveError> {
    let since = since.map(|v| format!("&since={v}")).unwrap_or_default();
    let annotation = item_type == "annotation";
    let max_bytes = if annotation { 256 * 1024 * 1024 } else { MAX_CHILD_BYTES };
    let mut start = 0;
    let mut bytes = 0usize;
    let deadline = Instant::now()
        + if annotation {
            Duration::from_secs(30)
        } else {
            CHILD_TIMEOUT
        };
    let mut expected = None;
    let mut keys = BTreeSet::new();
    loop {
        if cancelled() {
            return Err(LiveError::Cancelled);
        }
        if start >= MAX_CHILD_ROWS || bytes > max_bytes || Instant::now() >= deadline {
            return Err(LiveError::Limit);
        }
        let response = api::request(
            transport,
            library,
            &format!(
                "{}/items?itemType={item_type}&format=json&include=data&limit={CHILD_PAGE_SIZE}&start={start}{since}",
                prefix(library)
            ),
        )?;
        if cancelled() {
            return Err(LiveError::Cancelled);
        }
        bytes += response.body.len();
        if bytes > max_bytes {
            return Err(LiveError::Limit);
        }
        let total = response
            .header("Total-Results")
            .and_then(|value| value.parse::<usize>().ok())
            .ok_or(LiveError::Incomplete)?;
        if total > MAX_CHILD_ROWS {
            return Err(LiveError::Limit);
        }
        if super::live::metadata(&response)? != revision || expected.is_some_and(|count| count != total) {
            return Err(LiveError::Changing);
        }
        expected = Some(total);
        let rows: Vec<Value> = serde_json::from_slice(&response.body).map_err(|_| LiveError::Incomplete)?;
        if rows.len() > CHILD_PAGE_SIZE || start + rows.len() > total || rows.is_empty() && start != total {
            return Err(LiveError::Incomplete);
        }
        for row in &rows {
            let key = row
                .get("key")
                .and_then(Value::as_str)
                .filter(|key| valid_key(key))
                .ok_or(LiveError::Incomplete)?;
            let data = row.get("data").ok_or(LiveError::Incomplete)?;
            if data.get("itemType").and_then(Value::as_str) != Some(item_type)
                // A note is read without its own key; the others are joined by it.
                || data.get("key").map_or(item_type != "note", |value| value.as_str() != Some(key))
                || !keys.insert(key.to_owned())
            {
                return Err(LiveError::Incomplete);
            }
            if data
                .get("deleted")
                .is_some_and(|deleted| deleted == 1 || deleted == true)
            {
                continue;
            }
            if let Some(parent) = data.get("parentItem") {
                let parent = parent
                    .as_str()
                    .filter(|key| valid_key(key))
                    .ok_or(LiveError::Incomplete)?;
                visit(parent, data)?;
            } else if annotation {
                return Err(LiveError::Incomplete);
            }
        }
        start += rows.len();
        if start == total {
            return Ok(());
        }
    }
}

/// The item that the attachment `key` belongs to.
pub fn parent_of(transport: &mut impl Transport, library: Library, key: &str) -> Option<String> {
    let response = api::request(transport, library, &format!("{}/items/{key}", prefix(library))).ok()?;
    let row: Value = serde_json::from_slice(&response.body).ok()?;
    let data = row.get("data")?;
    (data.get("itemType")? == "attachment" && data.get("key")? == key)
        .then(|| data.get("parentItem")?.as_str())
        .flatten()
        .filter(|parent| valid_key(parent))
        .map(str::to_owned)
}

/// The attachments of `parent`, from Zotero's local API, in Zotero's order.
pub fn attachments(
    transport: &mut impl Transport,
    library: Library,
    parent: &str,
) -> Result<Vec<Attachment>, TextError> {
    if !valid_key(parent) {
        return Err(TextError::Malformed);
    }
    let response = api::request(
        transport,
        library,
        &format!(
            "{}/items/{parent}/children?itemType=attachment&limit={MAX_ATTACHMENTS}",
            prefix(library)
        ),
    )
    .map_err(TextError::Live)?;
    let rows: Vec<Value> = serde_json::from_slice(&response.body).map_err(|_| TextError::Malformed)?;
    Ok(rows
        .iter()
        .take(MAX_ATTACHMENTS)
        .filter_map(|row| {
            let data = row.get("data")?;
            let key = row.get("key")?.as_str()?;
            if data.get("itemType")?.as_str()? != "attachment"
                || data.get("parentItem")?.as_str()? != parent
                || data.get("key").and_then(Value::as_str) != Some(key)
                || !valid_key(key)
            {
                return None;
            }
            let bounded = |name: &str, limit: usize| {
                data.get(name)
                    .and_then(Value::as_str)
                    .filter(|text| text.len() <= limit)
                    .unwrap_or_default()
                    .to_owned()
            };
            let link_mode = data.get("linkMode").and_then(Value::as_str);
            let (imported, path) = location(data);
            Some(Attachment {
                revision: Fingerprint::of_bytes(&serde_json::to_vec(row).ok()?),
                key: key.to_owned(),
                title: bounded("title", 1024),
                content_type: bounded("contentType", 1024),
                link_only: link_mode == Some("linked_url"),
                path,
                imported,
            })
        })
        .collect())
}

/// The path reported by the running profile for a particular attachment.
/// The response is data, never a redirect to follow.
pub(crate) fn attachment_file(
    transport: &mut impl Transport,
    library: Library,
    key: &str,
) -> Result<Option<std::path::PathBuf>, LiveError> {
    let path = format!("{}/items/{key}/file/view/url", prefix(library));
    let response = match api::request(transport, library, &path) {
        Err(LiveError::Status(404) | LiveError::GroupNotFound) => return Ok(None),
        result => result?,
    };
    if response.body.len() > 8192 {
        return Err(LiveError::Limit);
    }
    let location = std::str::from_utf8(&response.body)
        .map_err(|_| LiveError::Incomplete)?
        .trim();
    let url = url::Url::parse(location).map_err(|_| LiveError::Incomplete)?;
    if url.scheme() != "file" || url.has_host() || url.query().is_some() || url.fragment().is_some() {
        return Err(LiveError::Incomplete);
    }
    Ok(url.to_file_path().ok())
}

/// What Zotero indexed for the attachment `key`, or `None` when it holds no
/// text for it. Zotero answers 404 for missing text.
pub fn indexed(transport: &mut impl Transport, library: Library, key: &str) -> Result<Option<Indexed>, TextError> {
    if !valid_key(key) {
        return Err(TextError::Malformed);
    }
    let response = match api::request(transport, library, &format!("{}/items/{key}/fulltext", prefix(library))) {
        Err(LiveError::Status(404) | LiveError::GroupNotFound) => return Ok(None),
        result => result.map_err(TextError::Live)?,
    };
    let answer: Value = serde_json::from_slice(&response.body).map_err(|_| TextError::Malformed)?;
    let text = answer
        .get("content")
        .and_then(Value::as_str)
        .ok_or(TextError::Malformed)?;
    if text.len() > MAX_TEXT_BYTES {
        return Err(TextError::TooLarge);
    }
    let count = |name: &str| match answer.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|count| u32::try_from(count).ok())
            .map(Some)
            .ok_or(TextError::Malformed),
    };
    Ok(Some(Indexed {
        revision: Fingerprint::of_bytes(&serde_json::to_vec(&answer).map_err(|_| TextError::Malformed)?),
        text: text.to_owned(),
        indexed_pages: count("indexedPages")?,
        total_pages: count("totalPages")?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zotero_local::api::{Response, TransportError};

    struct Fake(Vec<(&'static str, u16, String)>);
    impl Transport for Fake {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            let (wanted, status, body) = self.0.remove(0);
            assert_eq!(path, wanted);
            Ok(Response {
                status,
                headers: vec![
                    ("Zotero-API-Version".into(), "3".into()),
                    ("X-Zotero-Version".into(), "10.0".into()),
                ],
                body: body.into_bytes(),
            })
        }
    }

    #[test]
    fn a_reader_time_is_seconds_or_a_date_time() {
        assert_eq!(
            last_read(&serde_json::json!({"lastRead": 1_780_000_000})),
            Some(1_780_000_000)
        );
        assert_eq!(
            last_read(&serde_json::json!({"lastRead": "2026-12-10T01:00:00Z"})),
            Some(1_796_864_400)
        );
        for value in [
            serde_json::json!(null),
            serde_json::json!(0),
            serde_json::json!("soon"),
            serde_json::json!({}),
        ] {
            assert_eq!(last_read(&serde_json::json!({"lastRead": value})), None);
        }
        assert_eq!(last_read(&serde_json::json!({})), None);
    }

    fn child_page(version: &str, total: &str, body: Vec<u8>) -> Response {
        Response {
            status: 200,
            headers: vec![
                ("Zotero-API-Version".into(), "3".into()),
                ("X-Zotero-Version".into(), "10.0".into()),
                ("Zotero-Server-ID".into(), "invented".into()),
                ("Last-Modified-Version".into(), version.into()),
                ("Total-Results".into(), total.into()),
            ],
            body,
        }
    }

    struct Attachments {
        rows: Vec<Value>,
        requests: usize,
        oversized: bool,
    }

    impl Attachments {
        fn new(count: usize) -> Self {
            let rows = (0..count)
                .map(|i| {
                    let key = format!("PDF{i:05}");
                    serde_json::json!({"key":key,"data":{
                        "key":key,"itemType":"attachment","parentItem":format!("REF{i:05}"),
                        "contentType":"application/pdf","linkMode":"imported_file"
                    }})
                })
                .collect();
            Self {
                rows,
                requests: 0,
                oversized: false,
            }
        }
    }

    impl Transport for Attachments {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            if path.contains("itemType=note&") {
                return Ok(child_page("4", "0", b"[]".to_vec()));
            }
            self.requests += 1;
            let (limit, start) = path
                .strip_prefix("users/0/items?itemType=attachment&format=json&include=data&limit=")
                .unwrap()
                .split_once("&start=")
                .unwrap();
            let start = start.parse::<usize>().unwrap();
            let limit = limit.parse::<usize>().unwrap() + usize::from(self.oversized);
            let total = self.rows.len();
            let body = serde_json::to_vec(&self.rows[start..total.min(start + limit)]).unwrap();
            Ok(child_page("4", &total.to_string(), body))
        }
    }

    #[test]
    fn twenty_thousand_attachments_take_twenty_requests() {
        let mut transport = Attachments::new(20_000);
        let children = search_children(&mut transport, Library::User, ("invented", 4), &|| false);
        assert_eq!(transport.requests, 20);
        assert_eq!(children.attachments.len(), 20_000);
        assert_eq!(children.pdfs.unwrap().len(), 20_000);
    }

    #[test]
    fn the_reader_limit_counts_links_in_inventory_order_for_each_parent() {
        let mut transport = Attachments::new(MAX_ATTACHMENTS + 2);
        for row in &mut transport.rows[..=MAX_ATTACHMENTS] {
            row["data"]["parentItem"] = Value::from("REF00000");
        }
        transport.rows[0]["data"]["linkMode"] = Value::from("linked_url");
        transport.rows.swap(1, MAX_ATTACHMENTS);
        let children = search_children(&mut transport, Library::User, ("invented", 4), &|| false);
        let files = children.attachments;
        assert_eq!(files.len(), MAX_ATTACHMENTS + 1);
        assert!(files[..MAX_ATTACHMENTS - 1].iter().all(|file| file.listed));
        assert_eq!(files[MAX_ATTACHMENTS - 1].key, "PDF00001");
        assert!(!files[MAX_ATTACHMENTS - 1].listed);
        assert!(files[MAX_ATTACHMENTS].listed);
    }

    #[test]
    fn an_oversized_page_leaves_attachments_unknown() {
        let mut transport = Attachments::new(CHILD_PAGE_SIZE + 1);
        transport.oversized = true;
        let children = search_children(&mut transport, Library::User, ("invented", 4), &|| false);
        assert_eq!(children.pdfs, None);
        assert!(children.attachments.is_empty());
    }

    #[test]
    fn a_file_without_its_own_key_leaves_the_files_unknown() {
        struct Files(&'static str);
        impl Transport for Files {
            fn get(&mut self, path: &str) -> Result<Response, TransportError> {
                let file = |key: &str, own: &str| {
                    format!(
                        r#"{{"key":"{key}","data":{{{own}"itemType":"attachment","parentItem":"SYNTH001","linkMode":"linked_file","contentType":"application/pdf"}}}}"#
                    )
                };
                if path.contains("itemType=note") {
                    return Ok(child_page("4", "0", b"[]".to_vec()));
                }
                let files = [file("PDF00001", r#""key":"PDF00001","#), file("PDF00002", self.0)];
                Ok(child_page("4", "2", format!("[{}]", files.join(",")).into_bytes()))
            }
        }
        // A highlight of a file left out here would be missed, and another's page look certain.
        for (own, files) in [(r#""key":"PDF00002","#, Some(2)), ("", None)] {
            let children = search_children(&mut Files(own), Library::User, ("invented", 4), &|| false);
            assert_eq!(children.pdfs.map(|_| children.attachments.len()), files);
        }
    }

    #[test]
    fn a_failed_page_leaves_its_kind_unknown_but_keeps_the_other_kind() {
        struct Inventory(usize);
        impl Transport for Inventory {
            fn get(&mut self, path: &str) -> Result<Response, TransportError> {
                let (suffix, version, total, body) = [
                    (
                        "itemType=attachment&format=json&include=data&limit=1000&start=0",
                        "4",
                        "2",
                        r#"[{"key":"PDF00001","data":{"key":"PDF00001","itemType":"attachment","parentItem":"SYNTH001","contentType":"application/pdf"}}]"#,
                    ),
                    (
                        "itemType=attachment&format=json&include=data&limit=1000&start=1",
                        "5",
                        "2",
                        r#"[{"key":"PDF00002","data":{"key":"PDF00002","itemType":"attachment","parentItem":"SYNTH002","contentType":"application/pdf"}}]"#,
                    ),
                    (
                        "itemType=note&format=json&include=data&limit=1000&start=0",
                        "4",
                        "0",
                        "[]",
                    ),
                ][self.0];
                self.0 += 1;
                assert_eq!(path, format!("users/0/items?{suffix}"));
                Ok(child_page(version, total, body.as_bytes().to_vec()))
            }
        }
        let children = search_children(&mut Inventory(0), Library::User, ("invented", 4), &|| false);
        assert_eq!(children.pdfs, None);
        assert_eq!(children.notes, Some(BTreeSet::new()));
        assert!(children.attachments.is_empty());
    }

    #[test]
    fn attachments_belong_to_the_parent_and_fulltext_gives_counts() {
        let rows = serde_json::json!([
            {"key":"PDF00001","data":{"key":"PDF00001","itemType":"attachment","parentItem":"SYNTH001","title":"Invented PDF","contentType":"application/pdf","linkMode":"imported_file","filename":"invented.pdf"}},
            {"key":"LINK0001","data":{"key":"LINK0001","itemType":"attachment","parentItem":"SYNTH001","linkMode":"linked_url"}},
            {"key":"OTHER001","data":{"key":"OTHER001","itemType":"attachment","parentItem":"SYNTH999"}},
            {"key":"NOTE0001","data":{"key":"NOTE0001","itemType":"note","parentItem":"SYNTH001"}}
        ]);
        let mut fake = Fake(vec![(
            "groups/7/items/SYNTH001/children?itemType=attachment&limit=50",
            200,
            rows.to_string(),
        )]);
        let found = attachments(&mut fake, Library::Group(7), "SYNTH001").unwrap();
        assert_eq!(found.len(), 2);
        for (row, parent) in [(0, Some("SYNTH001")), (3, None)] {
            let key = rows[row]["key"].as_str().unwrap();
            let path = ["groups/7/items/PDF00001", "groups/7/items/NOTE0001"][row / 3];
            let mut fake = Fake(vec![(path, 200, rows[row].to_string())]);
            assert_eq!(parent_of(&mut fake, Library::Group(7), key).as_deref(), parent);
        }
        assert_eq!(found[0].title, "Invented PDF");
        assert!(!found[0].link_only && found[1].link_only);
        assert_eq!(
            (found[0].path.as_str(), found[1].path.as_str()),
            ("storage:invented.pdf", "")
        );

        let mut fake = Fake(vec![
            (
                "users/0/items/PDF00001/fulltext",
                200,
                serde_json::json!({"content":"One\u{c}Two","indexedPages":2,"totalPages":9}).to_string(),
            ),
            ("users/0/items/PDF00002/fulltext", 404, String::new()),
            ("users/0/items/PDF00003/fulltext", 200, r#"{"content":7}"#.into()),
        ]);
        let text = indexed(&mut fake, Library::User, "PDF00001").unwrap().unwrap();
        assert_eq!((text.indexed_pages, text.total_pages), (Some(2), Some(9)));
        assert_eq!(indexed(&mut fake, Library::User, "PDF00002"), Ok(None));
        assert_eq!(indexed(&mut fake, Library::User, "PDF00003"), Err(TextError::Malformed));
        assert_eq!(
            indexed(&mut fake, Library::User, "../x"),
            Err(TextError::Malformed),
            "a key never reaches a request path unchecked"
        );
    }
}
