//! Better BibTeX citation keys that Zotero's own citation key field does not
//! hold.
//!
//! Better BibTeX keeps keys in Zotero's `citationKey` field, which both
//! readers map. For read-only groups it keeps keys in `better-bibtex/read-only.json`.
//! Ibis reads a private copy of that file while Zotero is closed. While Zotero
//! runs, Better BibTeX's JSON-RPC endpoint on Zotero's own loopback port gives
//! the keys it serves for any library. Only the read-only methods
//! `user.groups` and `item.citationkey` are called, with no proxy and no
//! redirect (maintainer decision on #1231). The picker's suggestion also asks
//! Better BibTeX's CAYW endpoint which items are selected in Zotero's window
//! (`selected=1`), which reads the selection and opens no window.
//!
//! Keys are passed on as found: the shared mapper validates them and refuses
//! key output where they disagree with Zotero's own key or Extra. Any error
//! leaves the affected keys unknown. A successful batch can be published
//! independently of an interrupted scan.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::zotero_local::api::TransportError;
use serde_json::{Value, json};

use crate::zotero_local::{
    CONNECT_TIMEOUT, DEADLINE, DEFAULT_PORT, IO_TIMEOUT, ResponseReader, io_error, read_response,
};

/// As many records as the closed reader reads items.
pub const MAX_RECORDS: usize = 1_000_000;
/// Better BibTeX keys are short; a longer one marks a damaged store. With
/// [`MAX_RECORDS`] this bounds the memory a store's keys can hold.
const MAX_KEY_BYTES: usize = 256;
/// Item keys sent in one `item.citationkey` request. Better BibTeX looks each
/// one up by scanning all its keys on Zotero's main thread, so batches stay
/// small and a whole call is bounded.
const BATCH: usize = 500;
/// Item keys processed in one refresh or requested in one export.
const MAX_LIVE_KEYS: usize = 20_000;
/// Time for a pass over the selected libraries, or one export.
const KEYS_DEADLINE: Duration = Duration::from_secs(60);

pub(crate) struct KeyBudget {
    remaining: usize,
    pub(crate) until: Instant,
}

impl Default for KeyBudget {
    fn default() -> Self {
        Self {
            remaining: MAX_LIVE_KEYS,
            until: Instant::now() + KEYS_DEADLINE,
        }
    }
}

impl KeyBudget {
    pub(crate) fn exhausted(&self) -> bool {
        self.remaining == 0 || Instant::now() >= self.until
    }
}

/// The last completed batch and keys already checked, in Zotero item-key
/// order. A failed batch leaves the cursor at the last successful batch.
#[derive(Clone, Default)]
pub(crate) struct KeyScan {
    pub(crate) values: Arc<BTreeMap<String, String>>,
    after: Option<String>,
}

impl KeyScan {
    pub(crate) fn advance<'a>(
        &mut self,
        keys: impl Iterator<Item = &'a str>,
        budget: &mut KeyBudget,
        cancelled: &dyn Fn() -> bool,
        mut lookup: impl FnMut(&[&str], Instant) -> Result<BTreeMap<String, String>, BbtError>,
    ) -> Result<bool, BbtError> {
        let after = self.after.clone();
        let mut keys = keys
            .filter(|key| item_key_shape(key))
            .skip_while(|key| after.as_deref().is_some_and(|after| *key <= after))
            .peekable();
        while keys.peek().is_some() {
            if cancelled() || budget.exhausted() {
                return Ok(false);
            }
            let batch: Vec<_> = keys.by_ref().take(BATCH.min(budget.remaining)).collect();
            budget.remaining -= batch.len();
            let found = match lookup(&batch, budget.until) {
                Ok(found) => found,
                Err(error) => {
                    // These keys were requested but could not be verified.
                    for key in batch {
                        if self.values.contains_key(key) {
                            Arc::make_mut(&mut self.values).remove(key);
                        }
                    }
                    return Err(error);
                }
            };
            for key in &batch {
                if self.values.get(*key) == found.get(*key) {
                    continue;
                }
                let values = Arc::make_mut(&mut self.values);
                match found.get(*key) {
                    Some(value) => {
                        values.insert((*key).to_owned(), value.clone());
                    }
                    None => {
                        values.remove(*key);
                    }
                }
            }
            self.after = batch.last().map(|key| (*key).to_owned());
        }
        self.after = None;
        Ok(true)
    }
}

/// Why Better BibTeX keys could not be read. Fixed text; never library content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BbtError {
    /// No Better BibTeX store, or Zotero answers without Better BibTeX.
    #[error("Better BibTeX keys are not available")]
    Unavailable,
    #[error("Better BibTeX's keys could not be read")]
    Malformed,
    #[error("Better BibTeX holds more keys than Ibis reads")]
    TooLarge,
    #[error(transparent)]
    Transport(#[from] TransportError),
}

/// One key from a Better BibTeX store, addressed the way Zotero's database
/// addresses items: local library ID and item key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredKey {
    pub library_id: i64,
    pub item_key: String,
    pub citation_key: String,
}

/// Parses `better-bibtex/read-only.json`: an array of `{itemID, libraryID, itemKey,
/// citationKey}` records. Better BibTeX serves Zotero's own key over these, so
/// the caller uses one only for an item whose own key is empty.
pub fn read_only_keys(json: &[u8]) -> Result<Vec<StoredKey>, BbtError> {
    let records: Vec<Value> = serde_json::from_slice(json).map_err(|_| BbtError::Malformed)?;
    let mut keys = Vec::new();
    for record in records {
        let library_id = record
            .get("libraryID")
            .and_then(Value::as_i64)
            .ok_or(BbtError::Malformed)?;
        let item_key = record
            .get("itemKey")
            .and_then(Value::as_str)
            .ok_or(BbtError::Malformed)?;
        let citation_key = record.get("citationKey").and_then(Value::as_str);
        push(
            &mut keys,
            library_id,
            item_key.to_owned(),
            citation_key.map(str::to_owned),
        )?;
    }
    Ok(keys)
}

fn push(
    keys: &mut Vec<StoredKey>,
    library_id: i64,
    item_key: String,
    citation_key: Option<String>,
) -> Result<(), BbtError> {
    // Better BibTeX skips records without a key; so does Ibis.
    let Some(citation_key) = citation_key.filter(|key| !key.trim().is_empty()) else {
        return Ok(());
    };
    if !item_key_shape(&item_key) || citation_key.len() > MAX_KEY_BYTES {
        return Err(BbtError::Malformed);
    }
    if keys.len() == MAX_RECORDS {
        return Err(BbtError::TooLarge);
    }
    keys.push(StoredKey {
        library_id,
        item_key,
        citation_key,
    });
    Ok(())
}

/// Zotero item keys are eight upper-case letters and digits.
fn item_key_shape(key: &str) -> bool {
    key.len() == 8 && key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// A library as Better BibTeX names it: Zotero's local library ID and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BbtLibrary {
    pub library_id: i64,
    pub name: String,
}

/// Better BibTeX's JSON-RPC endpoint while Zotero runs.
#[derive(Debug, Clone, Copy)]
pub struct LiveBbt {
    port: u16,
}

/// An item selected in Zotero's window: its library (`None` for the
/// personal library, else the group's ID) and its item key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedItem {
    pub group: Option<i64>,
    pub key: String,
}

/// At most this many selected items become one suggestion.
pub const MAX_SELECTED: usize = 50;

impl Default for LiveBbt {
    fn default() -> Self {
        LiveBbt { port: DEFAULT_PORT }
    }
}

impl LiveBbt {
    /// Another port on this computer, for tests.
    pub fn on_port(port: u16) -> Self {
        LiveBbt { port }
    }

    /// Every library Better BibTeX knows (`user.groups`).
    pub fn libraries(&self) -> Result<Vec<BbtLibrary>, BbtError> {
        self.libraries_until(Instant::now() + DEADLINE)
    }
    pub(crate) fn libraries_until(&self, until: Instant) -> Result<Vec<BbtLibrary>, BbtError> {
        let result = self.call_until("user.groups", json!([false]), until)?;
        let list = result.as_array().ok_or(BbtError::Malformed)?;
        list.iter()
            .map(|library| {
                Ok(BbtLibrary {
                    library_id: library.get("id").and_then(Value::as_i64).ok_or(BbtError::Malformed)?,
                    name: library
                        .get("name")
                        .and_then(Value::as_str)
                        .ok_or(BbtError::Malformed)?
                        .to_owned(),
                })
            })
            .collect()
    }

    /// One batch of keys Better BibTeX serves (`item.citationkey`), by
    /// item key. `None` is the personal library. Pass only items whose own
    /// Zotero key is empty: Better BibTeX serves that key for every other
    /// item. Items without a key are left out; malformed item keys are never
    /// sent.
    pub(crate) fn key_batch(
        &self,
        library_id: Option<i64>,
        wanted: &[&str],
        until: Instant,
    ) -> Result<BTreeMap<String, String>, BbtError> {
        let mut found = BTreeMap::new();
        if wanted.len() > BATCH {
            return Err(BbtError::TooLarge);
        }
        let wanted: Vec<_> = wanted.iter().copied().filter(|key| item_key_shape(key)).collect();
        if wanted.is_empty() {
            return Ok(found);
        }
        let names: Vec<String> = wanted
            .iter()
            .map(|key| match library_id {
                Some(id) => format!("{id}:{key}"),
                None => (*key).to_owned(),
            })
            .collect();
        let result = self.call_until("item.citationkey", json!([names]), until)?;
        let map = result.as_object().ok_or(BbtError::Malformed)?;
        for (name, key) in wanted.iter().zip(&names) {
            match map.get(key) {
                // A key longer than any real one marks a damaged answer.
                Some(Value::String(citation_key)) if citation_key.len() > MAX_KEY_BYTES => {
                    return Err(BbtError::Malformed);
                }
                Some(Value::String(citation_key)) if !citation_key.trim().is_empty() => {
                    found.insert((*name).to_owned(), citation_key.clone());
                }
                Some(Value::String(_) | Value::Null) => {}
                // Better BibTeX answers for every key it was asked about.
                Some(_) | None => return Err(BbtError::Malformed),
            }
        }
        Ok(found)
    }

    /// Better BibTeX's own export of `citekeys` from one library
    /// (`item.export`), written with the person's Better BibTeX settings: in
    /// biblatex with its Better BibLaTeX translator, else with Better BibTeX.
    /// `None` is the personal library. Better BibTeX refuses a key it does not
    /// know, so the whole call fails rather than leave one out.
    pub fn export(&self, library_id: Option<i64>, citekeys: &[&str], biblatex: bool) -> Result<String, BbtError> {
        if citekeys.len() > MAX_LIVE_KEYS {
            return Err(BbtError::TooLarge);
        }
        if citekeys
            .iter()
            .any(|key| key.is_empty() || key.len() > MAX_KEY_BYTES || key.chars().any(char::is_control))
        {
            return Err(BbtError::Malformed);
        }
        let translator = if biblatex { "Better BibLaTeX" } else { "Better BibTeX" };
        let params = match library_id {
            Some(id) => json!([citekeys, translator, id]),
            None => json!([citekeys, translator]),
        };
        let until = Instant::now() + KEYS_DEADLINE;
        match self.call_until("item.export", params, until)? {
            Value::String(text) => Ok(text),
            _ => Err(BbtError::Malformed),
        }
    }

    /// The regular items selected in Zotero's window, in Zotero's order,
    /// through `GET /better-bibtex/cayw?selected=1&format=json`. Notes,
    /// attachments and anything past [`MAX_SELECTED`] are left out.
    pub fn selected(&self, deadline: Duration) -> Result<Vec<SelectedItem>, BbtError> {
        let request = format!(
            "GET /better-bibtex/cayw?selected=1&format=json HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\
             User-Agent: Ibis/{}\r\nAccept: application/json\r\nAccept-Encoding: identity\r\n\
             Connection: close\r\n\r\n",
            self.port,
            env!("CARGO_PKG_VERSION"),
        );
        let response = self.exchange(&request, Instant::now() + deadline.min(DEADLINE))?;
        match response.status {
            200 => {}
            404 => return Err(BbtError::Unavailable),
            _ => return Err(BbtError::Malformed),
        }
        // Nothing selected is an empty answer.
        if response.body.iter().all(u8::is_ascii_whitespace) {
            return Ok(Vec::new());
        }
        let picks: Vec<Value> = serde_json::from_slice(&response.body).map_err(|_| BbtError::Malformed)?;
        Ok(picks
            .iter()
            .filter(|pick| pick.get("note").is_none_or(Value::is_null))
            .filter(|pick| {
                !matches!(
                    pick.get("itemType").and_then(Value::as_str),
                    Some("note" | "attachment" | "annotation")
                )
            })
            .filter_map(|pick| selected_item(pick.get("uri")?.as_str()?))
            .take(MAX_SELECTED)
            .collect())
    }

    fn exchange(&self, request: &str, until: Instant) -> Result<crate::zotero_local::api::Response, BbtError> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let mut stream =
            TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|_| TransportError::Unreachable)?;
        stream
            .set_read_timeout(Some(IO_TIMEOUT))
            .map_err(|_| TransportError::Unreachable)?;
        stream
            .set_write_timeout(Some(IO_TIMEOUT))
            .map_err(|_| TransportError::Unreachable)?;
        stream.write_all(request.as_bytes()).map_err(io_error)?;
        Ok(read_response(ResponseReader {
            stream,
            until,
            bytes_left: None,
        })?)
    }

    fn call_until(&self, method: &str, params: Value, until: Instant) -> Result<Value, BbtError> {
        if Instant::now() >= until {
            return Err(TransportError::TimedOut.into());
        }
        let body = json!({"jsonrpc": "2.0", "method": method, "params": params, "id": 1}).to_string();
        let request = format!(
            "POST /better-bibtex/json-rpc HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUser-Agent: Ibis/{}\r\n\
             Content-Type: application/json\r\nAccept: application/json\r\nAccept-Encoding: identity\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            env!("CARGO_PKG_VERSION"),
            body.len()
        );
        let response = self.exchange(&request, until.min(Instant::now() + DEADLINE))?;
        // Zotero answers 404 when Better BibTeX is not installed. Anything but
        // 200 (including a redirect, which is never followed) is not an answer.
        match response.status {
            200 => {}
            404 => return Err(BbtError::Unavailable),
            _ => return Err(BbtError::Malformed),
        }
        let mut answer: Value = serde_json::from_slice(&response.body).map_err(|_| BbtError::Malformed)?;
        if answer.get("error").is_some() {
            return Err(BbtError::Malformed);
        }
        answer.get_mut("result").map(Value::take).ok_or(BbtError::Malformed)
    }
}

/// Zotero's item URI: `http://zotero.org/users/{local/ID or ID}/items/KEY` in
/// the personal library, `http://zotero.org/groups/ID/items/KEY` in a group.
fn selected_item(uri: &str) -> Option<SelectedItem> {
    let path = uri
        .strip_prefix("http://zotero.org/")
        .or_else(|| uri.strip_prefix("https://zotero.org/"))?;
    let (library, key) = path.rsplit_once("/items/")?;
    if !item_key_shape(key) {
        return None;
    }
    let group = match library.split_once('/')? {
        ("users", _) => None,
        ("groups", id) => Some(id.parse().ok()?),
        _ => return None,
    };
    Some(SelectedItem {
        group,
        key: key.to_owned(),
    })
}

#[cfg(test)]
#[path = "bbt/tests.rs"]
mod tests;
