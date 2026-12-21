//! Zotero 10's desktop write API, the one way Ibis writes to Zotero. The
//! server ID pins a destination to the authorized database. Creation is
//! fenced by a library version and removal by the version of the particular
//! item we added. A PDF goes with it as a stored attachment, uploaded to the
//! same local server and never anywhere else.

use super::{MARKER, Receipt, WriteError, WriteProblem};
use ibis_core::citable::CitableFields;
use ibis_core::contract::Fingerprint;
use ibis_core::contract::change::{ChangePresentation, ChangeSet, EntryChange, EntryChangeKind, FieldChange};
use ibis_core::zotero::Library;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use ureq::http::Response;
use ureq::{Agent, Body};

/// The local API of the Zotero listening on `port`.
pub(crate) fn root(port: u16) -> String {
    format!("http://127.0.0.1:{port}/api/")
}

/// The local API of a Zotero on its usual port.
fn default_root() -> String {
    root(ibis_sources::zotero_source::DEFAULT_PORT)
}
const SERVER: &str = "Zotero-Server-ID";
const VERSION: &str = "If-Unmodified-Since-Version";
const LAST_VERSION: &str = "Last-Modified-Version";

#[derive(Deserialize, Serialize)]
struct Grant {
    server: String,
    key: String,
}

pub(super) struct Client {
    root: String,
    server: String,
    key: Option<String>,
}

/// A PDF to store with a new item.
pub(crate) struct Pdf {
    pub title: String,
    pub bytes: Vec<u8>,
}

pub(super) struct Plan {
    library: Library,
    version: u64,
    key: String,
    item: Value,
    collection: Option<String>,
    marked: bool,
    /// The PDF and the key drawn for its attachment.
    pdf: Option<(Pdf, String)>,
}

/// What a write made.
pub(super) struct Made {
    /// The new item's version.
    pub version: u64,
    /// Version returned by the PDF write, if confirmed.
    pub attachment_version: Option<u64>,
}

impl Plan {
    /// The item this plan adds, as one added entry. Its key is drawn anew
    /// for each plan, so `confirm` names everything else.
    pub(super) fn preview(&self, name: &str) -> ChangeSet {
        let item = self.unkeyed();
        let pdf = self
            .pdf
            .as_ref()
            .map(|(pdf, _)| (&pdf.title, Fingerprint::of_bytes(&pdf.bytes)));
        let confirm = Fingerprint::of_bytes(
            &serde_json::to_vec(&(
                prefix(self.library),
                self.version,
                &item,
                &self.collection,
                self.marked,
                pdf,
            ))
            .unwrap_or_default(),
        );
        item_change_set(name, &item, confirm)
    }

    fn unkeyed(&self) -> Value {
        let mut item = self.item.clone();
        if let Some(item) = item.as_object_mut() {
            item.remove("key");
            item.remove("version");
        }
        item
    }

    /// The item as Zotero receives it, without the key drawn for it.
    pub(super) fn contents(&self) -> String {
        serde_json::to_string_pretty(&self.unkeyed()).unwrap_or_default()
    }

    pub(super) fn receipt(&self) -> Result<Receipt, WriteError> {
        let steps = if self.marked && self.collection.is_none() { 2 } else { 1 };
        let version = self.version.checked_add(steps).ok_or(WriteProblem::ZoteroWrite)?;
        Ok(Receipt::Zotero {
            key: self.key.clone(),
            version,
            attachment: self.pdf.as_ref().map(|(_, key)| key.clone()),
            attachment_version: None,
        })
    }
}

/// A new Zotero item as one added entry, each field it sets as an addition.
fn item_change_set(name: &str, item: &Value, confirm: Fingerprint) -> ChangeSet {
    let fields = item
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(field, value)| {
            let text = match value {
                Value::String(text) if !text.is_empty() => text.clone(),
                Value::String(_) | Value::Null => return None,
                Value::Array(list) if list.is_empty() => return None,
                other => other.to_string(),
            };
            Some(FieldChange::new(field.clone(), None, Some(text)))
        })
        .collect();
    let words = |id: &str| crate::catalogue::counted(id, &[], &[("count", 1)]).unwrap_or_default();
    ChangeSet {
        presentation: ChangePresentation::Inline,
        file: name.to_owned(),
        summary: words("bib-change-added"),
        apply: words("bib-change-apply"),
        entries: vec![EntryChange::new(
            EntryChangeKind::Added,
            item["title"].as_str().unwrap_or_default().to_owned(),
            None,
            None,
            fields,
        )],
        diff: String::new(),
        confirm,
    }
}

fn grant_path(settings: &Path) -> PathBuf {
    settings.with_file_name("zotero-write-authorization.json")
}

fn agent() -> &'static Agent {
    static CLIENT: OnceLock<Agent> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let builder = Agent::config_builder();
        #[cfg(test)]
        let builder = builder.middleware(tests::respond);
        builder
            .timeout_global(Some(Duration::from_secs(8)))
            .timeout_connect(Some(Duration::from_secs(2)))
            .max_redirects(0)
            .http_status_as_error(false)
            .proxy(None)
            .user_agent("Ibis")
            .build()
            .into()
    })
}

pub(super) fn server_id(root: &str) -> Result<String, WriteError> {
    let response = agent()
        .get(root)
        .call()
        .map_err(|_| WriteProblem::ZoteroAuthorization)?;
    if !response.status().is_success() || header(&response, "Zotero-API-Version") != Some("3") {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
    header(&response, SERVER)
        .filter(|id| safe_token(id))
        .map(str::to_owned)
        .ok_or_else(|| WriteProblem::ZoteroAuthorization.into())
}

/// Only the person's Settings action can ask Zotero to show its authorization dialog.
pub(super) fn authorize(settings: &Path) -> Result<(), WriteError> {
    let root = default_root();
    let server = server_id(&root)?;
    let response = agent()
        .post(format!("{root}local/authorize"))
        .config()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .header(SERVER, &server)
        .header("Content-Type", "application/json")
        .send(br#"{"appName":"Ibis"}"#.as_slice())
        .map_err(|_| WriteProblem::ZoteroAuthorization)?;
    if response.status().as_u16() != 200 || header(&response, SERVER) != Some(server.as_str()) {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
    let body: Value = read_json(response).map_err(|_| WriteProblem::ZoteroAuthorization)?;
    let key = body["key"]
        .as_str()
        .filter(|key| key.len() == 32 && safe_token(key))
        .filter(|_| body["remember"] == true)
        .ok_or(WriteProblem::ZoteroAuthorization)?;
    let grant = Grant {
        server,
        key: key.to_owned(),
    };
    let text = serde_json::to_string(&grant).map_err(|_| WriteProblem::NotSaved)?;
    crate::settings::backup::save(&grant_path(settings), &text, true).map_err(|_| WriteProblem::NotSaved)?;
    Ok(())
}

pub(super) fn authorized(settings: &Path, root: &str, server: &str) -> Result<Client, WriteError> {
    let bytes =
        crate::settings::read_regular_bytes(&grant_path(settings)).map_err(|_| WriteProblem::ZoteroAuthorization)?;
    let grant: Grant = serde_json::from_slice(&bytes).map_err(|_| WriteProblem::ZoteroAuthorization)?;
    if grant.server != server || grant.key.len() != 32 || !safe_token(&grant.key) {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
    Ok(Client {
        root: root.into(),
        server: server.into(),
        key: Some(grant.key),
    })
}

pub(super) fn existing(root: &str, server: &str, library: Library, key: &str) -> Result<Option<u64>, WriteError> {
    Client {
        root: root.into(),
        server: server.into(),
        key: None,
    }
    .item_version(library, key)
}

fn checked_child<'a>(
    children: &[Value],
    attachment: Option<(&'a str, u64)>,
) -> Result<Option<(&'a str, u64)>, WriteError> {
    match (children, attachment) {
        ([], _) => Ok(None),
        ([child], Some((key, version))) if valid_key(key) && child["key"] == key && child["version"] == version => {
            Ok(attachment)
        }
        _ => Err(WriteProblem::Changed.into()),
    }
}

impl Client {
    pub(super) fn library_version(&self, library: Library) -> Result<u64, WriteError> {
        let response = self.get(&format!("{}/items?format=versions&limit=1", prefix(library)))?;
        if response.status().as_u16() != 200 {
            return Err(WriteProblem::NotOpen.into());
        }
        header(&response, LAST_VERSION)
            .and_then(|version| version.parse().ok())
            .ok_or_else(|| WriteProblem::ZoteroWrite.into())
    }

    pub(super) fn prepare(
        &self,
        library: Library,
        version: u64,
        fields: &Map<String, Value>,
        marked: bool,
        pdf: Option<Pdf>,
    ) -> Result<Plan, WriteError> {
        let arxiv = super::Identity::new(fields)
            .ids
            .into_iter()
            .find(|id| id.kind == "arxiv");
        let mut item = crate::online::zotero_item(
            &CitableFields::new(fields.clone()),
            arxiv.as_ref().map(|id| id.value.as_str()),
        );
        let item_type = item["itemType"].as_str().ok_or(WriteProblem::Invalid)?.to_owned();
        let template: Value = read_json(self.get(&format!("items/new?itemType={item_type}"))?)?;
        let template = template
            .as_object()
            .filter(|template| template.get("itemType") == Some(&item["itemType"]))
            .ok_or(WriteProblem::ZoteroWrite)?;
        if let Some(creators) = item["creators"].as_array_mut() {
            let creator_types: Vec<Value> =
                read_json(self.get(&format!("itemTypeCreatorTypes?itemType={item_type}"))?)?;
            creators.retain(|creator| {
                creator_types
                    .iter()
                    .any(|kind| kind["creatorType"] == creator["creatorType"])
            });
        }
        let item_fields = item.as_object_mut().ok_or(WriteProblem::Invalid)?;
        let mut extra = Vec::new();
        for (source, name) in [("DOI", "DOI"), ("ISBN", "ISBN"), ("PMID", "PMID"), ("PMCID", "PMCID")] {
            if !template.contains_key(name)
                && let Some(value) = fields.get(source).and_then(Value::as_str)
            {
                extra.push(format!("{name}: {value}"));
            }
        }
        item_fields.retain(|name, _| template.contains_key(name));
        if !extra.is_empty() && template.contains_key("extra") {
            item_fields.insert("extra".into(), json!(extra.join("\n")));
        }
        let collection = if marked { self.collection(library)? } else { None };
        let key = self.free_key(library)?;
        let pdf = pdf
            .map(|pdf| self.free_key(library).map(|key| (pdf, key)))
            .transpose()?;
        item["key"] = json!(key);
        item["version"] = json!(0);
        Ok(Plan {
            library,
            version,
            key,
            item,
            collection,
            marked,
            pdf,
        })
    }

    fn free_key(&self, library: Library) -> Result<String, WriteError> {
        let key = key();
        if self.item_version(library, &key)?.is_some() {
            return Err(WriteProblem::KeyTaken.into());
        }
        Ok(key)
    }

    pub(super) fn add(&self, mut plan: Plan) -> Result<Made, WriteError> {
        let library = prefix(plan.library);
        if plan.marked {
            let collection = match plan.collection {
                Some(key) => key,
                None => {
                    let (key, version) = self.create(
                        &format!("{library}/collections"),
                        plan.version,
                        json!({"name":MARKER, "parentCollection":false}),
                    )?;
                    plan.version = version;
                    key
                }
            };
            plan.item["tags"] = json!([{"tag": MARKER}]);
            plan.item["collections"] = json!([collection]);
        }
        let (key, version) = self.create(&format!("{library}/items"), plan.version, plan.item)?;
        if key != plan.key {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        // The item exists from here on: a PDF that does not follow is
        // reported with it, so a retry cannot add the item twice.
        // Never adopt versions read back after the write. They might
        // already include another editor's changes.
        let attachment_version = plan
            .pdf
            .and_then(|(pdf, attachment)| self.attach(&library, &key, &attachment, version, &pdf).ok());
        Ok(Made {
            version,
            attachment_version,
        })
    }

    /// Store `pdf` as the item `parent`'s attachment `key`: create the
    /// attachment, then upload its bytes to this same server and register
    /// them, as Zotero's file upload asks.
    fn attach(&self, library: &str, parent: &str, key: &str, version: u64, pdf: &Pdf) -> Result<u64, WriteError> {
        use md5::{Digest, Md5};
        let item = json!({
            "key": key, "version": 0, "itemType": "attachment", "parentItem": parent,
            "linkMode": "imported_file", "title": pdf.title, "filename": pdf.title,
            "contentType": "application/pdf", "tags": [], "relations": {},
        });
        let (created, created_version) = self.create(&format!("{library}/items"), version, item)?;
        if created != key {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        let file = format!("{library}/items/{key}/file");
        let md5: String = Md5::digest(&pdf.bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let modified = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_millis());
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("md5", &md5)
            .append_pair("filename", &pdf.title)
            .append_pair("filesize", &pdf.bytes.len().to_string())
            .append_pair("mtime", &modified.to_string())
            .finish();
        let response = self.post_form(&file, &form)?;
        if response.status().as_u16() != 200 {
            return Err(self.status(&response).into());
        }
        let upload: Value = read_json(response)?;
        if upload["exists"] == 1 {
            return Ok(created_version);
        }
        let text = |name: &str| upload[name].as_str().ok_or(WriteProblem::ZoteroWrite);
        let (url, upload_key) = (text("url")?, text("uploadKey")?);
        // The bytes go to this Zotero and nowhere else.
        if !url.starts_with(&format!("{}local/uploads/", self.root)) {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        let body = [
            upload["prefix"].as_str().unwrap_or_default().as_bytes(),
            &pdf.bytes,
            upload["suffix"].as_str().unwrap_or_default().as_bytes(),
        ]
        .concat();
        let sent = agent()
            .post(url)
            .header(SERVER, &self.server)
            .header(
                "Zotero-API-Key",
                self.key.as_deref().ok_or(WriteProblem::ZoteroAuthorization)?,
            )
            .header("Content-Type", text("contentType").unwrap_or("application/pdf"))
            .send(body.as_slice())
            .map_err(|_| WriteProblem::ZoteroWrite)?;
        if sent.status().as_u16() != 201 {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("upload", upload_key)
            .finish();
        let registered = self.post_form(&file, &form)?;
        if registered.status().as_u16() != 204 || header(&registered, SERVER) != Some(self.server.as_str()) {
            return Err(self.status(&registered).into());
        }
        header(&registered, LAST_VERSION)
            .and_then(|version| version.parse().ok())
            .ok_or_else(|| WriteProblem::ZoteroWrite.into())
    }

    fn post_form(&self, path: &str, form: &str) -> Result<Response<Body>, WriteError> {
        agent()
            .post(format!("{}{path}", self.root))
            .header(SERVER, &self.server)
            .header(
                "Zotero-API-Key",
                self.key.as_deref().ok_or(WriteProblem::ZoteroAuthorization)?,
            )
            .header("If-None-Match", "*")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send(form.as_bytes())
            .map_err(|_| WriteProblem::ZoteroWrite.into())
    }

    /// This is callable only by the journal's undo of its own receipt. The
    /// one child it may have is the PDF it was added with.
    pub(super) fn remove(
        &self,
        library: Library,
        key: &str,
        version: u64,
        attachment: Option<(&str, u64)>,
    ) -> Result<(), WriteError> {
        if !valid_key(key) {
            return Err(WriteProblem::Invalid.into());
        }
        let path = format!("{}/items/{key}", prefix(library));
        let current = self.get(&path)?;
        if current.status().as_u16() == 404 {
            return Ok(());
        }
        let item: Value = read_json(current)?;
        if matches!(item["data"]["deleted"], Value::Bool(true)) || item["data"]["deleted"] == 1 {
            return Ok(());
        }
        let children: Vec<Value> = read_json(self.get(&format!("{path}/children?limit=2"))?)?;
        if item["version"].as_u64() != Some(version) {
            return Err(WriteProblem::Changed.into());
        }
        if let Some((child_key, child_version)) = checked_child(&children, attachment)? {
            self.trash(&format!("{}/items/{child_key}", prefix(library)), child_version)?;
        }
        self.trash(&path, version)
    }

    fn trash(&self, path: &str, version: u64) -> Result<(), WriteError> {
        let response = agent()
            .patch(format!("{}{path}", self.root))
            .header(SERVER, &self.server)
            .header(
                "Zotero-API-Key",
                self.key.as_deref().ok_or(WriteProblem::ZoteroAuthorization)?,
            )
            .header(VERSION, version.to_string())
            .header("Content-Type", "application/json")
            .send(br#"{"deleted":1}"#.as_slice())
            .map_err(|_| WriteProblem::ZoteroWrite)?;
        match response.status().as_u16() {
            404 | 204 if header(&response, SERVER) == Some(self.server.as_str()) => Ok(()),
            status => Err(refused(status, path).unwrap_or_else(|| self.status(&response)).into()),
        }
    }

    fn create(&self, path: &str, version: u64, object: Value) -> Result<(String, u64), WriteError> {
        let bytes = serde_json::to_vec(&[object]).map_err(|_| WriteProblem::Invalid)?;
        let response = agent()
            .post(format!("{}{path}", self.root))
            .header(SERVER, &self.server)
            .header(
                "Zotero-API-Key",
                self.key.as_deref().ok_or(WriteProblem::ZoteroAuthorization)?,
            )
            .header(VERSION, version.to_string())
            .header("Content-Type", "application/json")
            .send(bytes.as_slice())
            .map_err(|_| WriteProblem::ZoteroWrite)?;
        if response.status().as_u16() != 200 || header(&response, SERVER) != Some(self.server.as_str()) {
            let refusal = refused(response.status().as_u16(), path);
            return Err(refusal.unwrap_or_else(|| self.status(&response)).into());
        }
        let version = header(&response, LAST_VERSION)
            .and_then(|version| version.parse().ok())
            .ok_or(WriteProblem::ZoteroWrite)?;
        let body: Value = read_json(response)?;
        if body.pointer("/failed/0").is_some() || body.pointer("/unchanged/0").is_some() {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        let key = body
            .pointer("/successful/0/key")
            .or_else(|| body.pointer("/success/0"))
            .and_then(Value::as_str)
            .filter(|key| valid_key(key))
            .ok_or(WriteProblem::ZoteroWrite)?;
        Ok((key.to_owned(), version))
    }

    fn collection(&self, library: Library) -> Result<Option<String>, WriteError> {
        for start in (0..10_000).step_by(100) {
            let path = format!("{}/collections/top?limit=100&start={start}", prefix(library));
            let page: Vec<Value> = read_json(self.get(&path)?)?;
            if let Some(found) = page.iter().find(|entry| entry["data"]["name"] == MARKER) {
                return found["key"]
                    .as_str()
                    .filter(|key| valid_key(key))
                    .map(|key| Some(key.to_owned()))
                    .ok_or_else(|| WriteProblem::ZoteroWrite.into());
            }
            if page.len() < 100 {
                return Ok(None);
            }
        }
        Err(WriteProblem::ZoteroWrite.into())
    }

    fn item_version(&self, library: Library, key: &str) -> Result<Option<u64>, WriteError> {
        if !valid_key(key) {
            return Err(WriteProblem::Invalid.into());
        }
        let response = self.get(&format!("{}/items/{key}", prefix(library)))?;
        match response.status().as_u16() {
            404 => Ok(None),
            200 => {
                let body: Value = read_json(response)?;
                body["version"]
                    .as_u64()
                    .map(Some)
                    .ok_or_else(|| WriteProblem::ZoteroWrite.into())
            }
            _ => Err(self.status(&response).into()),
        }
    }

    fn get(&self, path: &str) -> Result<Response<Body>, WriteError> {
        let response = agent()
            .get(format!("{}{path}", self.root))
            .header(SERVER, &self.server)
            .header("Accept", "application/json")
            .call()
            .map_err(|_| WriteProblem::ZoteroWrite)?;
        if header(&response, SERVER) != Some(self.server.as_str()) || !matches!(response.status().as_u16(), 200 | 404) {
            return Err(self.status(&response).into());
        }
        Ok(response)
    }

    fn status(&self, response: &Response<Body>) -> WriteProblem {
        match response.status().as_u16() {
            401 | 403 => WriteProblem::ZoteroAuthorization,
            412 => WriteProblem::Changed,
            _ => WriteProblem::ZoteroWrite,
        }
    }
}

/// A write a group refuses with 403: the account may read the group but not
/// add to it. Zotero names no such right ahead of the write.
pub(super) fn refused(status: u16, path: &str) -> Option<WriteProblem> {
    (status == 403 && path.starts_with("groups/")).then_some(WriteProblem::ZoteroReadOnly)
}

fn header<'a>(response: &'a Response<Body>, name: &str) -> Option<&'a str> {
    response.headers().get(name)?.to_str().ok()
}

fn read_json<T: serde::de::DeserializeOwned>(mut response: Response<Body>) -> Result<T, WriteError> {
    if response.status().as_u16() != 200 {
        return Err(WriteProblem::ZoteroWrite.into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(|_| WriteProblem::ZoteroWrite)?;
    serde_json::from_slice(&bytes).map_err(|_| WriteProblem::ZoteroWrite.into())
}

fn prefix(library: Library) -> String {
    match library {
        Library::User => "users/0".into(),
        Library::Group(id) => format!("groups/{id}"),
    }
}

fn safe_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 64
        && token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

const ALPHABET: &[u8] = b"23456789ABCDEFGHIJKLMNPQRSTUVWXYZ";

fn valid_key(key: &str) -> bool {
    key.len() == 8 && key.bytes().all(|byte| ALPHABET.contains(&byte))
}

fn key() -> String {
    let bits = RandomState::new().hash_one(0);
    (0..8)
        .map(|n| char::from(ALPHABET[((bits >> (n * 5)) & 31) as usize]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, io::Read};

    struct Request {
        line: String,
        headers: std::collections::BTreeMap<String, String>,
        body: Vec<u8>,
    }

    impl Request {
        fn json(&self) -> Value {
            serde_json::from_slice(&self.body).unwrap_or(Value::Null)
        }
    }

    /// A Zotero that answers each request with the next scripted reply,
    /// after `check` has looked at it.
    fn zotero(
        steps: usize,
        mut check: impl FnMut(usize, &Request, &str) -> (String, &'static str, u64, Value) + Send + 'static,
    ) -> (Client, impl FnOnce()) {
        let web = false;
        let client = Client {
            root: ROOT.into(),
            server: "InventedServer".into(),
            key: Some("a".repeat(32)),
        };
        let mut step = 0;
        SCRIPT.set(Some(Box::new(move |request| {
            assert!(step < steps, "unexpected request {}", request.line);
            if web {
                assert!(!request.headers.contains_key("zotero-server-id"));
            } else {
                assert_eq!(request.headers["zotero-server-id"], "InventedServer");
            }
            assert_eq!(
                request.headers.contains_key("zotero-api-key"),
                web || !request.line.starts_with("GET ")
            );
            let (path, status, version, body) = check(step, request, ROOT);
            assert_eq!(request.line, path);
            step += 1;
            REMAINING.set(steps - step);
            if status == "drop" {
                return Err(ureq::Error::ConnectionFailed);
            }
            Ok(Response::builder()
                .status(status[..3].parse::<u16>().unwrap())
                .header(SERVER, "InventedServer")
                .header(LAST_VERSION, version)
                .body(Body::builder().data(body.to_string()))
                .unwrap())
        })));
        REMAINING.set(steps);
        (client, || {
            SCRIPT.set(None);
            assert_eq!(REMAINING.get(), 0, "unconsumed API requests");
        })
    }

    const ROOT: &str = "http://127.0.0.1:23119/api/";
    type Reply = Result<Response<Body>, ureq::Error>;
    type Script = Box<dyn FnMut(&Request) -> Reply>;
    thread_local! {
        static SCRIPT: RefCell<Option<Script>>=const {RefCell::new(None)};
        static REMAINING: std::cell::Cell<usize>=const {std::cell::Cell::new(0)};
    }

    pub(super) fn respond(req: ureq::http::Request<ureq::SendBody>, _: ureq::middleware::MiddlewareNext) -> Reply {
        let (parts, body) = req.into_parts();
        let mut data = vec![];
        body.into_reader().read_to_end(&mut data).unwrap();
        let request = Request {
            line: format!("{} {}", parts.method, parts.uri.path_and_query().unwrap()),
            headers: parts
                .headers
                .iter()
                .map(|(k, v)| (k.as_str().to_owned(), v.to_str().unwrap().to_owned()))
                .collect(),
            body: data,
        };
        SCRIPT.with_borrow_mut(|script| script.as_mut().expect("unscripted Zotero request")(&request))
    }

    fn drawn_key(request: &Request) -> String {
        let path = request.line.split_whitespace().nth(1).unwrap();
        let key = path.rsplit('/').next().unwrap().to_owned();
        assert!(valid_key(&key));
        key
    }

    #[test]
    fn zotero_puts_an_addition_in_the_tag_and_collection_and_trashes_only_its_version() {
        let mut item_key = String::new();
        let (client, worker) = zotero(10, move |step, request, _| {
            let payload = request.json();
            match step {
                0 => (
                    "GET /api/groups/42/items?format=versions&limit=1".into(),
                    "200 OK",
                    7,
                    json!({}),
                ),
                1 => (
                    "GET /api/items/new?itemType=book".into(),
                    "200 OK",
                    7,
                    json!({"itemType":"book","title":"","extra":"","creators":[]}),
                ),
                2 => (
                    "GET /api/itemTypeCreatorTypes?itemType=book".into(),
                    "200 OK",
                    7,
                    json!([{"creatorType":"author"}]),
                ),
                3 => (
                    "GET /api/groups/42/collections/top?limit=100&start=0".into(),
                    "200 OK",
                    7,
                    json!([]),
                ),
                4 => {
                    item_key = drawn_key(request);
                    (
                        format!("GET /api/groups/42/items/{item_key}"),
                        "404 Not Found",
                        7,
                        Value::Null,
                    )
                }
                5 => {
                    assert_eq!(request.headers["if-unmodified-since-version"], "7");
                    assert_eq!(payload, json!([{"name":MARKER,"parentCollection":false}]));
                    (
                        "POST /api/groups/42/collections".into(),
                        "200 OK",
                        8,
                        json!({"successful":{"0":{"key":"ABCD2345"}}}),
                    )
                }
                6 => {
                    assert_eq!(request.headers["if-unmodified-since-version"], "8");
                    assert_eq!(payload[0]["key"], item_key);
                    assert_eq!(payload[0]["version"], 0);
                    assert_eq!(payload[0]["title"], "Invented atlas");
                    assert_eq!(payload[0]["tags"], json!([{"tag":MARKER}]));
                    assert_eq!(payload[0]["collections"], json!(["ABCD2345"]));
                    (
                        "POST /api/groups/42/items".into(),
                        "200 OK",
                        9,
                        json!({"successful":{"0":{"key":item_key}}}),
                    )
                }
                7 => (
                    format!("GET /api/groups/42/items/{item_key}"),
                    "200 OK",
                    9,
                    json!({"version":9}),
                ),
                8 => (
                    format!("GET /api/groups/42/items/{item_key}/children?limit=2"),
                    "200 OK",
                    9,
                    json!([]),
                ),
                _ => {
                    assert_eq!(request.headers["if-unmodified-since-version"], "9");
                    assert_eq!(payload, json!({"deleted":1}));
                    (
                        format!("PATCH /api/groups/42/items/{item_key}"),
                        "204 No Content",
                        10,
                        Value::Null,
                    )
                }
            }
        });
        let library = Library::Group(42);
        let version = client.library_version(library).unwrap();
        let fields = json!({"type":"book","title":"Invented atlas","author":[{"family":"Vale"}]});
        let plan = client
            .prepare(library, version, fields.as_object().unwrap(), true, None)
            .unwrap();
        let Receipt::Zotero {
            key,
            version,
            attachment: None,
            attachment_version: None,
        } = plan.receipt().unwrap()
        else {
            panic!("Zotero receipt")
        };
        let made = client.add(plan).unwrap();
        assert_eq!((made.version, made.attachment_version), (version, None));
        client.remove(library, &key, version, None).unwrap();
        worker();
    }

    #[test]
    fn undo_never_adopts_the_current_version_of_an_edited_attachment() {
        let child = [json!({"key":"EFGH5678","version":9})];
        for expected in [None, Some(("EFGH5678", 6)), Some(("OTHER567", 9))] {
            assert_eq!(
                checked_child(&child, expected).unwrap_err().kind(),
                WriteProblem::Changed
            );
        }
        let expected = Some(("EFGH5678", 9));
        assert_eq!(checked_child(&child, expected).unwrap(), expected);
    }

    #[test]
    fn a_pdf_is_uploaded_to_the_same_zotero_and_trashed_with_its_item() {
        let bytes = b"%PDF-1.4 invented".to_vec();
        let md5: String = {
            use md5::{Digest, Md5};
            Md5::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect()
        };
        let sent = bytes.clone();
        let (mut item_key, mut attachment_key) = (String::new(), String::new());
        let (client, worker) = zotero(14, move |step, request, root| {
            let payload = request.json();
            let form: std::collections::BTreeMap<String, String> =
                url::form_urlencoded::parse(&request.body).into_owned().collect();
            match step {
                0 => (
                    "GET /api/users/0/items?format=versions&limit=1".into(),
                    "200 OK",
                    3,
                    json!({}),
                ),
                1 => (
                    "GET /api/items/new?itemType=book".into(),
                    "200 OK",
                    3,
                    json!({"itemType":"book","title":"","creators":[]}),
                ),
                2 => (
                    "GET /api/itemTypeCreatorTypes?itemType=book".into(),
                    "200 OK",
                    3,
                    json!([{"creatorType":"author"}]),
                ),
                3 => {
                    item_key = drawn_key(request);
                    (
                        format!("GET /api/users/0/items/{item_key}"),
                        "404 Not Found",
                        3,
                        Value::Null,
                    )
                }
                4 => {
                    attachment_key = drawn_key(request);
                    (
                        format!("GET /api/users/0/items/{attachment_key}"),
                        "404 Not Found",
                        3,
                        Value::Null,
                    )
                }
                5 => {
                    assert_eq!(payload[0]["key"], item_key);
                    assert!(payload[0].get("tags").is_none(), "a person's addition is not marked");
                    (
                        "POST /api/users/0/items".into(),
                        "200 OK",
                        4,
                        json!({"successful":{"0":{"key":item_key}}}),
                    )
                }
                6 => {
                    assert_eq!(request.headers["if-unmodified-since-version"], "4");
                    assert_eq!(payload[0]["key"], attachment_key);
                    assert_eq!(payload[0]["parentItem"], item_key);
                    assert_eq!(payload[0]["linkMode"], "imported_file");
                    assert_eq!(payload[0]["title"], "invented.pdf");
                    (
                        "POST /api/users/0/items".into(),
                        "200 OK",
                        5,
                        json!({"successful":{"0":{"key":attachment_key}}}),
                    )
                }
                7 => {
                    assert_eq!(request.headers["if-none-match"], "*");
                    assert_eq!(form["md5"], md5);
                    assert_eq!(form["filename"], "invented.pdf");
                    assert_eq!(form["filesize"], sent.len().to_string());
                    (
                        format!("POST /api/users/0/items/{attachment_key}/file"),
                        "200 OK",
                        5,
                        json!({
                            "url": format!("{root}local/uploads/UPLOAD1"), "uploadKey": "UPLOAD1",
                            "contentType": "application/pdf", "prefix": "", "suffix": "",
                        }),
                    )
                }
                8 => {
                    assert_eq!(request.body, sent);
                    ("POST /api/local/uploads/UPLOAD1".into(), "201 Created", 5, Value::Null)
                }
                9 => {
                    assert_eq!(form["upload"], "UPLOAD1");
                    (
                        format!("POST /api/users/0/items/{attachment_key}/file"),
                        "204 No Content",
                        6,
                        Value::Null,
                    )
                }
                10 => (
                    format!("GET /api/users/0/items/{item_key}"),
                    "200 OK",
                    6,
                    json!({"version":4}),
                ),
                11 => (
                    format!("GET /api/users/0/items/{item_key}/children?limit=2"),
                    "200 OK",
                    6,
                    json!([{"key":attachment_key, "version":6}]),
                ),
                12 => {
                    assert_eq!(request.headers["if-unmodified-since-version"], "6");
                    (
                        format!("PATCH /api/users/0/items/{attachment_key}"),
                        "204 No Content",
                        7,
                        Value::Null,
                    )
                }
                _ => {
                    assert_eq!(request.headers["if-unmodified-since-version"], "4");
                    (
                        format!("PATCH /api/users/0/items/{item_key}"),
                        "204 No Content",
                        8,
                        Value::Null,
                    )
                }
            }
        });
        let library = Library::User;
        let version = client.library_version(library).unwrap();
        let fields = json!({"type":"book","title":"Invented atlas"});
        let pdf = Pdf {
            title: "invented.pdf".into(),
            bytes,
        };
        let plan = client
            .prepare(library, version, fields.as_object().unwrap(), false, Some(pdf))
            .unwrap();
        let Receipt::Zotero {
            key,
            attachment: Some(attachment),
            ..
        } = plan.receipt().unwrap()
        else {
            panic!("the receipt names the attachment")
        };
        let made = client.add(plan).unwrap();
        assert_eq!((made.version, made.attachment_version), (4, Some(6)));
        client
            .remove(
                library,
                &key,
                made.version,
                Some((&attachment, made.attachment_version.unwrap())),
            )
            .unwrap();
        worker();
    }

    #[test]
    fn a_missing_or_different_item_cannot_settle_a_lost_create_reply() {
        use crate::write::{Destination, Proposal, Proposals, Status};
        let temp = tempfile::tempdir().unwrap();
        let store = Proposals::new(temp.path().join("journal"));
        let _lock = store.lock().unwrap();
        let (client, worker) = zotero(2, |step, _, _| {
            let (status, body) = if step == 0 {
                ("404 Not Found", Value::Null)
            } else {
                (
                    "200 OK",
                    json!({"key":"ABCD2345","version":8,"data":{"title":"Someone else's book"}}),
                )
            };
            ("GET /api/users/0/items/ABCD2345".into(), status, 8, body)
        });
        let target = Destination::Zotero {
            library: ibis_core::contract::LibraryId::new("invented").unwrap(),
            zotero: Library::User,
            server: client.server.clone(),
            name: "Invented".into(),
        };
        let mut proposal = Proposal::by_person(
            target,
            json!({"type":"book","title":"A map"}).as_object().unwrap().clone(),
        );
        proposal.status = Status::Writing;
        proposal.receipt = Some(Receipt::Zotero {
            key: "ABCD2345".into(),
            version: 7,
            attachment: None,
            attachment_version: None,
        });
        store.create(proposal, vec![]).unwrap();
        for _ in 0..2 {
            let recovered = store.recover(store.list().unwrap(), &client.root).unwrap();
            assert_eq!(recovered[0].status, Status::Writing);
        }
        worker();
    }

    #[test]
    fn a_failed_individual_item_is_never_a_success() {
        let (client, worker) = zotero(1, |_, _, _| {
            (
                "POST /api/users/0/items".into(),
                "200 OK",
                4,
                json!({"success":{"0":"ABCD2345"},"failed":{"0":{"code":412}}}),
            )
        });
        assert!(client.create("users/0/items", 3, json!({"key":"ABCD2345"})).is_err());
        worker();
    }
}
