//! The text Zotero indexed for an attachment (decision 0055).
//!
//! Zotero keeps it in `.zotero-ft-cache` in the attachment's storage folder and
//! records how many pages it indexed. While Zotero runs, its local API answers
//! with both at `items/KEY/fulltext`; while it is closed, the private database
//! copy gives the counts and [`crate::zotero_local::closed::read_text_cache`] the file.
//!
//! Zotero's PDF worker (`getFulltext` in zotero/pdf-worker `src/pdf/index.js`)
//! ends every page with a blank line and puts a form feed between pages, then
//! trims the whole text. Older Zotero, through pdftotext, ended each page with
//! a form feed. Neither is proof on its own: a trimmed empty first or last page
//! moves every break. So page breaks are trusted only when they separate exactly
//! the number of pages Zotero recorded; otherwise the text has no pages.

use super::valid_key;
use crate::zotero_local::api::{Transport, TransportError};
use ibis_core::contract::Fingerprint;
use ibis_core::zotero::Library;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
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
}
impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Attachment { private }")
    }
}

/// Fixed reasons only: no text, key or path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextError {
    Transport(TransportError),
    /// Zotero answered, but not as its local API does.
    Malformed,
    TooLarge,
}

/// The pages of `text`, first to last, when its page breaks separate exactly
/// the `indexed` pages Zotero recorded.
pub fn pages(text: &str, indexed: Option<u32>) -> Option<Vec<&str>> {
    let indexed = usize::try_from(indexed?).ok().filter(|count| *count > 0)?;
    // pdftotext ended the last page with a form feed too.
    let text = text.strip_suffix('\u{c}').unwrap_or(text);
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

/// A bounded inventory read with the library, before a search can use it.
#[derive(Default, PartialEq, Eq)]
pub(crate) struct SearchChildren {
    pub pdfs: BTreeSet<String>,
    pub notes: BTreeSet<String>,
    pub note_text: Vec<(String, String)>,
    pub attachments: Vec<(String, String, u64)>,
    /// Each parent's newest reader time among its attachments (Zotero 9 and
    /// later), in seconds since 1970.
    pub read: BTreeMap<String, i64>,
}

pub(crate) fn search_children(
    transport: &mut impl Transport,
    library: Library,
    cancelled: &dyn Fn() -> bool,
) -> SearchChildren {
    let mut found = SearchChildren::default();
    let _ = visit_children(transport, library, ChildKind::Pdf, cancelled, |parent, data| {
        if pdf(data) {
            found.pdfs.insert(parent.to_owned());
        }
        if let Some(time) = last_read(data) {
            let newest = found.read.entry(parent.to_owned()).or_default();
            *newest = (*newest).max(time);
        }
        if matches!(
            data.get("linkMode").and_then(Value::as_str),
            Some("imported_file" | "imported_url" | "linked_file")
        ) && let Some(key) = data.get("key").and_then(Value::as_str).filter(|key| valid_key(key))
        {
            let version = data.get("version").and_then(Value::as_u64).unwrap_or_default();
            found.attachments.push((parent.to_owned(), key.to_owned(), version));
        }
    });
    let _ = visit_children(transport, library, ChildKind::Note, cancelled, |parent, data| {
        found.notes.insert(parent.to_owned());
        if let Some(note) = data
            .get("note")
            .and_then(Value::as_str)
            .filter(|note| note.len() <= 64 * 1024)
        {
            found.note_text.push((parent.to_owned(), note.to_owned()));
        }
    });
    found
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

fn visit_children(
    transport: &mut impl Transport,
    library: Library,
    kind: ChildKind,
    cancelled: &dyn Fn() -> bool,
    mut visit: impl FnMut(&str, &Value),
) -> Result<(), super::live::LiveError> {
    use super::live::LiveError;
    let item_type = match kind {
        ChildKind::Pdf => "attachment",
        ChildKind::Note => "note",
    };
    let mut start = 0;
    let mut bytes = 0usize;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut expected = None;
    loop {
        if cancelled() {
            return Err(LiveError::Cancelled);
        }
        if start >= 100_000 || bytes > 32 * 1024 * 1024 || Instant::now() >= deadline {
            return Err(LiveError::Limit);
        }
        let response = transport
            .get(&format!(
                "{}/items?itemType={item_type}&format=json&include=data&limit=100&start={start}",
                prefix(library)
            ))
            .map_err(LiveError::Transport)?;
        if response.status != 200 || response.header("Zotero-API-Version") != Some("3") {
            return Err(LiveError::Status(response.status));
        }
        bytes += response.body.len();
        if bytes > 32 * 1024 * 1024 {
            return Err(LiveError::Limit);
        }
        let total = response
            .header("Total-Results")
            .and_then(|value| value.parse::<usize>().ok())
            .ok_or(LiveError::Incomplete)?;
        let version = response.header("Last-Modified-Version").unwrap_or_default();
        let revision = (total, version.to_owned());
        if expected.as_ref().is_some_and(|expected| expected != &revision) {
            return Err(LiveError::Changing);
        }
        expected = Some(revision);
        let rows: Vec<Value> = serde_json::from_slice(&response.body).map_err(|_| LiveError::Incomplete)?;
        if rows.len() > 100 || start + rows.len() > total || rows.is_empty() && start != total {
            return Err(LiveError::Incomplete);
        }
        for row in &rows {
            if let Some(data) = row.get("data")
                && data.get("itemType").and_then(Value::as_str) == Some(item_type)
                && data
                    .get("deleted")
                    .is_none_or(|deleted| deleted != 1 && deleted != true)
                && let Some(parent) = data
                    .get("parentItem")
                    .and_then(Value::as_str)
                    .filter(|key| valid_key(key))
            {
                visit(parent, data);
            }
        }
        start += rows.len();
        if start == total {
            return Ok(());
        }
    }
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
    let response = transport
        .get(&format!(
            "{}/items/{parent}/children?itemType=attachment&limit={MAX_ATTACHMENTS}",
            prefix(library)
        ))
        .map_err(TextError::Transport)?;
    if response.status != 200 || response.header("Zotero-API-Version") != Some("3") {
        return Err(TextError::Malformed);
    }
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
            let path = match link_mode {
                Some("imported_file" | "imported_url") => Some(bounded("filename", 1024))
                    .filter(|name| !name.is_empty())
                    .map(|name| format!("storage:{name}")),
                Some("linked_file") => Some(bounded("path", 4096)),
                _ => None,
            };
            Some(Attachment {
                revision: Fingerprint::of_bytes(&serde_json::to_vec(row).ok()?),
                key: key.to_owned(),
                title: bounded("title", 1024),
                content_type: bounded("contentType", 1024),
                link_only: link_mode == Some("linked_url"),
                path: path.unwrap_or_default(),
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
) -> Option<std::path::PathBuf> {
    let response = transport
        .get(&format!("{}/items/{key}/file/view/url", prefix(library)))
        .ok()?;
    if response.status != 200 || response.header("Zotero-API-Version") != Some("3") || response.body.len() > 8192 {
        return None;
    }
    let location = std::str::from_utf8(&response.body).ok()?.trim();
    let url = url::Url::parse(location).ok()?;
    if url.scheme() != "file" || url.has_host() || url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    url.to_file_path().ok()
}

/// What Zotero indexed for the attachment `key`, or `None` when it holds no
/// text for it. Zotero releases without this endpoint also answer 404.
pub fn indexed(transport: &mut impl Transport, library: Library, key: &str) -> Result<Option<Indexed>, TextError> {
    if !valid_key(key) {
        return Err(TextError::Malformed);
    }
    let response = transport
        .get(&format!("{}/items/{key}/fulltext", prefix(library)))
        .map_err(TextError::Transport)?;
    if response.status == 404 {
        return Ok(None);
    }
    if response.status != 200 || response.header("Zotero-API-Version") != Some("3") {
        return Err(TextError::Malformed);
    }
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
    use crate::zotero_local::api::Response;

    struct Fake(Vec<(&'static str, u16, String)>);
    impl Transport for Fake {
        fn get(&mut self, path: &str) -> Result<Response, TransportError> {
            let (wanted, status, body) = self.0.remove(0);
            assert_eq!(path, wanted);
            Ok(Response {
                status,
                headers: vec![("Zotero-API-Version".into(), "3".into())],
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
