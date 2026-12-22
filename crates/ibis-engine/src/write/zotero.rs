//! The desktop and web APIs share the same checks and write protocol.
//! Keep grants, upload destinations and version spaces strictly separate.

use super::handoff::{DirectWriter, storage};
use super::{Destination, MARKER, Receipt, WriteError, WriteProblem};
use crate::Cancellation;
use ibis_core::citable::CitableFields;
use ibis_core::contract::change::{ChangePresentation, ChangeSet, EntryChange, EntryChangeKind, FieldChange};
use ibis_core::contract::{Fingerprint, ItemRef, LibraryId};
use ibis_core::zotero::{Library, WebLibrary};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub enum Route {
    Local { server: String, profile: LibraryId },
    Web { account: u64 },
}

#[derive(Clone)]
pub(crate) struct Client {
    root: String,
    pub(super) route: Route,
    key: String,
}

pub(crate) fn library(target: WebLibrary) -> Library {
    match target {
        WebLibrary::Group(id) => Library::Group(id),
        WebLibrary::User(_) => Library::User,
    }
}

/// A PDF to store with a new item.
pub(crate) struct Pdf {
    pub title: String,
    pub bytes: Vec<u8>,
}

pub(super) struct Plan {
    library: Library,
    version: u64,
    route: Route,
    item: Value,
    collection: Option<String>,
    marked: bool,
    pdf: Option<Pdf>,
}

/// What a write made.
pub(super) struct Made {
    /// The new item's version.
    pub version: u64,
    /// Version returned by the PDF write, if confirmed.
    pub attachment_version: Option<u64>,
}

impl Plan {
    pub(super) fn preview(&self, name: &str) -> ChangeSet {
        let pdf = self
            .pdf
            .as_ref()
            .map(|pdf| (&pdf.title, Fingerprint::of_bytes(&pdf.bytes)));
        let confirm = Fingerprint::of_bytes(
            &serde_json::to_vec(&(
                &self.route,
                self.library,
                self.version,
                &self.item,
                &self.collection,
                self.marked,
                pdf,
            ))
            .unwrap_or_default(),
        );
        item_change_set(name, &self.item, confirm)
    }

    pub(super) fn contents(&self) -> String {
        serde_json::to_string_pretty(&self.item).unwrap_or_default()
    }

    pub(super) fn receipt(&self, client: &Client) -> Result<Receipt, WriteError> {
        let steps = if self.marked && self.collection.is_none() { 2 } else { 1 };
        let version = self.version.checked_add(steps).ok_or(WriteProblem::ZoteroWrite)?;
        Ok(Receipt::Zotero {
            key: client.free_key(self.library)?,
            version,
            attachment: self.pdf.as_ref().map(|_| client.free_key(self.library)).transpose()?,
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
        destructive: false,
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

pub(crate) fn server_id(root: &str) -> Result<String, WriteError> {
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

fn local_key(server: &str) -> Result<Option<String>, WriteError> {
    Ok(
        ibis_os::secrets::read(ibis_os::secrets::ibis(&format!("zotero-local-{server}")))?
            .filter(|key| key.len() == 32 && safe_token(key)),
    )
}

pub(super) fn authorized() -> bool {
    if cfg!(test) || crate::settings::test_profile() {
        return false;
    }
    server_id(&default_root())
        .and_then(|server| local_key(&server))
        .is_ok_and(|key| key.is_some())
}

/// Only the person's Settings action can ask Zotero to show its authorization dialog.
pub(super) fn authorize() -> Result<(), WriteError> {
    if cfg!(test) || crate::settings::test_profile() {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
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
    ibis_os::secrets::write(ibis_os::secrets::ibis(&format!("zotero-local-{server}")), key).map_err(WriteError::from)
}

pub(crate) fn connect(settings: &Path, root: &str, route: &Route, library: Library) -> Result<Client, WriteError> {
    if crate::settings::test_profile() || cfg!(test) {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
    let (root, key) = match route {
        Route::Local { server, .. } => {
            if server_id(root)? != *server {
                return Err(WriteProblem::Changed.into());
            }
            let key = local_key(server)?.ok_or(WriteProblem::ZoteroAuthorization)?;
            (root.to_owned(), key)
        }
        Route::Web { account } => {
            let target = match library {
                Library::User => WebLibrary::User(*account),
                Library::Group(id) => WebLibrary::Group(id),
            };
            let (verified, key) = crate::service::zotero_web::write_key(settings, target)?;
            if verified != *account {
                return Err(WriteProblem::ZoteroAuthorization.into());
            }
            ("https://api.zotero.org/".into(), key)
        }
    };
    Ok(Client {
        root,
        route: route.clone(),
        key,
    })
}

pub(super) fn existing(
    settings: &Path,
    root: &str,
    route: &Route,
    library: Library,
    key: &str,
) -> Result<Option<u64>, WriteError> {
    let client = match route {
        Route::Local { .. } => Client {
            root: root.into(),
            route: route.clone(),
            key: String::new(),
        },
        Route::Web { .. } => connect(settings, root, route, library)?,
    };
    client.item_version(library, key)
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
        let response = self.get(&format!("{}/items?format=versions&limit=1", self.prefix(library)))?;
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
        let collection = if marked {
            self.collection(library, MARKER)?
        } else {
            None
        };
        Ok(Plan {
            library,
            version,
            route: self.route.clone(),
            item,
            collection,
            marked,
            pdf,
        })
    }

    fn free_key(&self, library: Library) -> Result<String, WriteError> {
        let key = key()?;
        if self.item_version(library, &key)?.is_some() {
            return Err(WriteProblem::KeyTaken.into());
        }
        Ok(key)
    }

    pub(super) fn add(&self, mut plan: Plan, expected: &str, attachment: Option<&str>) -> Result<Made, WriteError> {
        if self.route != plan.route || !valid_key(expected) {
            return Err(WriteProblem::Changed.into());
        }
        plan.item["key"] = json!(expected);
        plan.item["version"] = json!(0);
        let library = self.prefix(plan.library);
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
        if key != expected {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        // The item exists from here on: a PDF that does not follow is
        // reported with it, so a retry cannot add the item twice.
        // Never adopt versions read back after the write. They might
        // already include another editor's changes.
        let attachment_version = plan
            .pdf
            .zip(attachment)
            .and_then(|(pdf, attachment)| self.attach(&library, &key, attachment, version, &pdf).ok());
        Ok(Made {
            version,
            attachment_version,
        })
    }

    /// Store `pdf` as the item `parent`'s attachment `key`: create the
    /// attachment, then upload its bytes to this same server and register
    /// them, as Zotero's file upload asks.
    pub(super) fn attach(
        &self,
        library: &str,
        parent: &str,
        key: &str,
        version: u64,
        pdf: &Pdf,
    ) -> Result<u64, WriteError> {
        let item = json!({
            "key": key, "version": 0, "itemType": "attachment", "parentItem": parent,
            "linkMode": "imported_file", "title": pdf.title, "filename": pdf.title,
            "contentType": "application/pdf", "tags": [], "relations": {},
        });
        let (created, created_version) = self.create(&format!("{library}/items"), version, item)?;
        if created != key {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        self.upload(library, key, created_version, pdf)
    }

    pub(super) fn resume(
        &self,
        library: &str,
        parent: &str,
        key: &str,
        child: &Value,
        pdf: &Pdf,
    ) -> Result<u64, WriteError> {
        let data = &child["data"];
        if data["parentItem"] != parent
            || data["itemType"] != "attachment"
            || data["linkMode"] != "imported_file"
            || data["filename"] != pdf.title
            || data["contentType"] != "application/pdf"
        {
            return Err(WriteProblem::Changed.into());
        }
        let version = child["version"].as_u64().ok_or(WriteProblem::ZoteroWrite)?;
        if data["md5"] == checksum(pdf) {
            return Ok(version);
        }
        if !data["md5"].is_null() {
            return Err(WriteProblem::Changed.into());
        }
        self.upload(library, key, version, pdf)
    }

    fn upload(&self, library: &str, key: &str, created_version: u64, pdf: &Pdf) -> Result<u64, WriteError> {
        let file = format!("{library}/items/{key}/file");
        let md5 = checksum(pdf);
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
        if response.status().as_u16() != 200 || !self.pinned(&response) {
            return Err(self.status(&response).into());
        }
        let upload: Value = read_json(response)?;
        if upload["exists"] == 1 {
            return Ok(created_version);
        }
        let text = |name: &str| upload[name].as_str().ok_or(WriteProblem::ZoteroWrite);
        let (url, upload_key) = (text("url")?, text("uploadKey")?);
        let send = self.agent().post(url);
        let send = match &self.route {
            Route::Local { .. }
                if url
                    .strip_prefix(&format!("{}local/uploads/", self.root))
                    .is_some_and(safe_token) =>
            {
                self.headers(send, true)
            }
            // The signed storage request must never carry the API key.
            Route::Web { .. } if storage_url(url) => send,
            _ => return Err(WriteProblem::ZoteroWrite.into()),
        };
        let body = [
            upload["prefix"].as_str().unwrap_or_default().as_bytes(),
            &pdf.bytes,
            upload["suffix"].as_str().unwrap_or_default().as_bytes(),
        ]
        .concat();
        let sent = send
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
        if registered.status().as_u16() != 204 || !self.pinned(&registered) {
            return Err(self.status(&registered).into());
        }
        header(&registered, LAST_VERSION)
            .and_then(|version| version.parse().ok())
            .ok_or_else(|| WriteProblem::ZoteroWrite.into())
    }

    fn post_form(&self, path: &str, form: &str) -> Result<Response<Body>, WriteError> {
        self.headers(self.agent().post(format!("{}{path}", self.root)), true)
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
        let path = format!("{}/items/{key}", self.prefix(library));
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
            self.trash(&format!("{}/items/{child_key}", self.prefix(library)), child_version)?;
        }
        self.trash(&path, version)
    }

    fn trash(&self, path: &str, version: u64) -> Result<(), WriteError> {
        let response = self
            .headers(self.agent().patch(format!("{}{path}", self.root)), true)
            .header(VERSION, version.to_string())
            .header("Content-Type", "application/json")
            .send(br#"{"deleted":1}"#.as_slice())
            .map_err(|_| WriteProblem::ZoteroWrite)?;
        match response.status().as_u16() {
            404 | 204 if self.pinned(&response) => Ok(()),
            status => Err(refused(status, path).unwrap_or_else(|| self.status(&response)).into()),
        }
    }

    fn create(&self, path: &str, version: u64, object: Value) -> Result<(String, u64), WriteError> {
        let (body, version) = self.post_objects(path, version, &[object])?;
        Ok((
            written_key(&body, 0).ok_or(WriteProblem::ZoteroWrite)?.to_owned(),
            version,
        ))
    }

    fn post_objects(&self, path: &str, version: u64, objects: &[impl Serialize]) -> Result<(Value, u64), WriteError> {
        let bytes = serde_json::to_vec(objects).map_err(|_| WriteProblem::Invalid)?;
        let response = self
            .headers(self.agent().post(format!("{}{path}", self.root)), true)
            .header(VERSION, version.to_string())
            .header("Content-Type", "application/json")
            .send(bytes.as_slice())
            .map_err(|_| WriteProblem::ZoteroWrite)?;
        if !self.pinned(&response) {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        if response.status().as_u16() != 200 {
            let refusal = refused(response.status().as_u16(), path);
            return Err(refusal.unwrap_or_else(|| self.status(&response)).into());
        }
        let version = header(&response, LAST_VERSION)
            .and_then(|version| version.parse().ok())
            .ok_or(WriteProblem::ZoteroWrite)?;
        Ok((read_json(response)?, version))
    }

    fn collection(&self, library: Library, name: &str) -> Result<Option<String>, WriteError> {
        for start in (0..10_000).step_by(100) {
            let path = format!("{}/collections/top?limit=100&start={start}", self.prefix(library));
            let page: Vec<Value> = read_json(self.get(&path)?)?;
            if let Some(found) = page.iter().find(|entry| entry["data"]["name"] == name) {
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

    fn agent(&self) -> &'static Agent {
        #[cfg(test)]
        if self.root.starts_with("http://127.0.0.1:") {
            return agent();
        }
        static WEB: OnceLock<Agent> = OnceLock::new();
        match self.route {
            Route::Local { .. } => agent(),
            Route::Web { .. } => WEB.get_or_init(crate::online::http::updates_agent),
        }
    }

    fn pinned(&self, response: &Response<Body>) -> bool {
        match &self.route {
            Route::Local { server, .. } => header(response, SERVER) == Some(server),
            Route::Web { .. } => true,
        }
    }

    fn headers<B>(&self, request: ureq::RequestBuilder<B>, write: bool) -> ureq::RequestBuilder<B> {
        let request = request.header("Zotero-API-Version", "3");
        match &self.route {
            Route::Local { server, .. } if !write => request.header(SERVER, server),
            Route::Local { server, .. } => request.header(SERVER, server).header("Zotero-API-Key", &self.key),
            Route::Web { .. } => request.header("Zotero-API-Key", &self.key),
        }
    }

    pub(super) fn prefix(&self, library: Library) -> String {
        match (library, &self.route) {
            (Library::User, Route::Web { account }) => format!("users/{account}"),
            (Library::User, _) => "users/0".into(),
            (Library::Group(id), _) => format!("groups/{id}"),
        }
    }

    pub(super) fn item(&self, library: Library, key: &str) -> Result<Option<Value>, WriteError> {
        if !valid_key(key) {
            return Err(WriteProblem::Invalid.into());
        }
        let response = self.get(&format!("{}/items/{key}", self.prefix(library)))?;
        if response.status().as_u16() == 404 {
            return Ok(None);
        }
        let item: Value = read_json(response)?;
        if item["key"] != key
            || !item["version"].is_u64()
            || item["data"]["deleted"] == true
            || item["data"]["deleted"] == 1
        {
            return Err(WriteProblem::Changed.into());
        }
        Ok(Some(item))
    }

    fn item_version(&self, library: Library, key: &str) -> Result<Option<u64>, WriteError> {
        Ok(self.item(library, key)?.and_then(|item| item["version"].as_u64()))
    }

    /// Key first. Search results are candidates only. Reject ambiguous,
    /// conflicting or truncated answers instead of guessing from a title.
    pub(super) fn lookup(
        &self,
        library: Library,
        key: Option<&str>,
        fields: &Map<String, Value>,
    ) -> Result<Option<(String, u64)>, WriteError> {
        let scoped = key.map(|key| self.item(library, key)).transpose()?.flatten();
        let doi = |s: &str| ibis_core::identifier::public_doi(s).map(|id| id.to_ascii_lowercase());
        let wanted = fields
            .get("DOI")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(|s| doi(s).ok_or(WriteProblem::Invalid))
            .transpose()?;
        let mut found: Option<(String, u64)> = None;
        let mut consider = |item: &Value, direct: bool| -> Result<(), WriteError> {
            let data = &item["data"];
            let remote = data["DOI"]
                .as_str()
                .and_then(doi)
                .or_else(|| data["extra"].as_str()?.lines().find_map(&doi));
            if direct && (wanted != remote || wanted.is_none() && fields.get("title") != data.get("title")) {
                return Err(WriteProblem::KeyTaken.into());
            }
            if direct || wanted.is_some() && wanted == remote {
                let key = item["key"]
                    .as_str()
                    .filter(|key| valid_key(key))
                    .ok_or(WriteProblem::ZoteroWrite)?;
                let version = item["version"].as_u64().ok_or(WriteProblem::ZoteroWrite)?;
                if data["deleted"] == true
                    || data["deleted"] == 1
                    || found
                        .replace((key.to_owned(), version))
                        .is_some_and(|old| old.0 != key || old.1 != version)
                {
                    return Err(WriteProblem::Repeated.into());
                }
            }
            Ok(())
        };
        if let Some(item) = scoped {
            consider(&item, true)?;
        }
        if let Some(id) = &wanted {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("q", id)
                .finish();
            for offset in (0..10000).step_by(100) {
                let response = self.get(&format!(
                    "{}/items/top?{query}&qmode=everything&limit=100&start={offset}",
                    self.prefix(library)
                ))?;
                let total = header(&response, "Total-Results").and_then(|s| s.parse::<usize>().ok());
                let items: Vec<Value> = read_json(response)?;
                for item in &items {
                    consider(item, false)?;
                }
                if items.len() < 100 {
                    if total.is_some_and(|n| n > offset + items.len()) {
                        return Err(WriteProblem::ZoteroWrite.into());
                    }
                    return Ok(found);
                }
            }
            return Err(WriteProblem::TooLarge.into());
        }
        Ok(found)
    }

    /// The local API rejects numeric personal scopes other than its
    /// signed-in user. Never infer an account from users/0 or a title.
    pub(crate) fn verify_scope(&self, target: WebLibrary) -> Result<(), WriteError> {
        let path = match target {
            WebLibrary::User(id) => format!("users/{id}"),
            WebLibrary::Group(id) => format!("groups/{id}"),
        };
        let response = self.get(&format!("{path}/items?format=versions&limit=1"))?;
        if response.status().as_u16() != 200 {
            return Err(WriteProblem::ZoteroAuthorization.into());
        }
        Ok(())
    }
    fn get(&self, path: &str) -> Result<Response<Body>, WriteError> {
        let response = self
            .headers(self.agent().get(format!("{}{path}", self.root)), false)
            .header("Accept", "application/json")
            .call()
            .map_err(|_| WriteProblem::ZoteroWrite)?;
        if !self.pinned(&response) || !matches!(response.status().as_u16(), 200 | 404) {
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

fn written_key(body: &Value, index: usize) -> Option<&str> {
    let i = index.to_string();
    if body["failed"].get(&i).is_some() || body["unchanged"].get(&i).is_some() {
        return None;
    }
    let created = body["successful"].get(&i).map(|item| &item["key"]);
    let success = body["success"].get(&i);
    if created.zip(success).is_some_and(|(a, b)| a != b) {
        return None;
    }
    created.or(success)?.as_str().filter(|key| valid_key(key))
}

#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CollectionReport {
    pub library: String,
    pub name: String,
    /// A top-level collection with this name already exists. Never merge into it.
    pub existing: Option<String>,
    pub members: Vec<String>,
    pub duplicates: Vec<String>,
    pub unresolved: Vec<String>,
    pub confirm: Option<Fingerprint>,
    pub receipt: Option<CollectionReceipt>,
}

pub(crate) fn collection_library(library: Library, web: bool, language: ibis_core::contract::Language) -> String {
    let service = crate::catalogue::say(
        language,
        if web {
            "picker-native-zotero-web"
        } else {
            "picker-native-zotero"
        },
        &[],
    );
    match library {
        Library::User => service,
        Library::Group(id) => {
            let group = crate::catalogue::say(language, "picker-group-library", &[("id", &id.to_string())]);
            format!("{service} · {group}")
        }
    }
}

impl CollectionReport {
    pub(crate) fn has_findings(&self) -> bool {
        self.existing.is_some()
            || !self.unresolved.is_empty()
            || self
                .receipt
                .as_ref()
                .is_some_and(|r| r.version.is_none() || r.added != r.expected)
    }

    pub(crate) fn summary(&self, language: ibis_core::contract::Language) -> String {
        let say = |id, args: &[(&str, &str)]| crate::catalogue::say(language, id, args);
        let title = match &self.receipt {
            Some(r) if r.version.is_none() => "collection-unknown",
            Some(r) if r.added != r.expected => "collection-partial",
            Some(_) => "collection-saved",
            None if self.existing.is_some() => "collection-existing",
            None if self.confirm.is_none() => "collection-empty",
            None => "collection-review",
        };
        let mut lines = vec![say(title, &[("name", &self.name), ("library", &self.library)])];
        if let Some(r) = &self.receipt {
            lines.push(say(
                "collection-receipt",
                &[
                    ("key", &r.key),
                    ("added", &r.added.len().to_string()),
                    ("total", &r.expected.len().to_string()),
                ],
            ));
        }
        for (id, keys) in [
            ("collection-members", &self.members),
            ("collection-duplicates", &self.duplicates),
            ("collection-unresolved", &self.unresolved),
        ] {
            if !keys.is_empty() {
                lines.push(say(id, &[("keys", &keys.join(", "))]));
            }
        }
        lines.join("\n")
    }
}

/// Persist the proposed key before POST. A collection and its membership
/// updates are separate writes. Never infer success from a 200 alone.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CollectionReceipt {
    pub key: String,
    pub version: Option<u64>,
    pub operation: Fingerprint,
    pub expected: Vec<String>,
    pub added: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct Citation<'a> {
    pub label: &'a str,
    pub resolved: Option<(&'a ItemRef, &'a Fingerprint, &'a ItemRef)>,
}

impl DirectWriter {
    /// Only keys witnessed by this installation can stand in for an
    /// active provider handle. Peer acknowledgements have no write version.
    fn collection_links(&self) -> Result<HashMap<ItemRef, String>, WriteError> {
        let Some(target) = self.target else {
            return Ok(HashMap::new());
        };
        let mut stmt = self
            .local
            .db
            .prepare(
                "SELECT item,external FROM zotero_jobs WHERE target=? AND version IS NOT NULL AND external IS NOT NULL",
            )
            .map_err(storage)?;
        let links = stmt
            .query_map([target.to_string()], |row| {
                Ok((
                    ItemRef {
                        library: self.local.id.clone(),
                        key: row.get(0)?,
                    },
                    row.get(1)?,
                ))
            })
            .map_err(storage)?;
        links.collect::<Result<_, _>>().map_err(storage)
    }
}

impl crate::Engine {
    pub(crate) fn cited_collection(
        &self,
        library: &LibraryId,
        name: &str,
        citations: &[Citation<'_>],
        confirm: Option<&Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<CollectionReport, WriteError> {
        let settings = self.write_settings()?;
        let destination = self.zotero_destination(&settings, Some(library))?;
        let Destination::Zotero { zotero, ref route, .. } = destination else {
            return Err(WriteProblem::LibraryKind.into());
        };
        let authorize = || connect(&settings, &self.zotero_root(), route, zotero);
        let client = authorize()?;
        let _journal = self.project_store()?.lock()?;
        let writer = crate::library::store::LocalLibrary::direct_writer(&settings, &client, zotero)?;
        let request = CollectionRequest {
            destination: &destination,
            name,
            citations,
            confirm,
            cancel,
        };
        client.collect(&writer, request, authorize)
    }
}

struct CollectionRequest<'a> {
    destination: &'a Destination,
    name: &'a str,
    citations: &'a [Citation<'a>],
    confirm: Option<&'a Fingerprint>,
    cancel: &'a Cancellation,
}

#[derive(Serialize)]
struct Membership {
    key: String,
    version: u64,
    collections: Vec<String>,
}

impl Client {
    // Read just the scoped identities. The manuscript and its citation keys
    // never go to Zotero. Missing or trashed items cannot be created here.
    fn members(
        &self,
        library: Library,
        keys: &[String],
        cancel: &Cancellation,
    ) -> Result<HashMap<String, Membership>, WriteError> {
        let mut items = HashMap::new();
        for batch in keys.chunks(50) {
            super::cancelled(cancel)?;
            let path = format!("{}/items?itemKey={}&limit=50", self.prefix(library), batch.join(","));
            let page: Vec<Value> = read_json(self.get(&path)?)?;
            for item in page {
                let key = item["key"]
                    .as_str()
                    .filter(|k| batch.iter().any(|s| s == k))
                    .ok_or(WriteProblem::ZoteroWrite)?;
                let data = &item["data"];
                if data["deleted"] == true || data["deleted"] == 1 || data["parentItem"].is_string() {
                    continue;
                }
                let collections: Vec<String> =
                    serde_json::from_value(data["collections"].clone()).map_err(|_| WriteProblem::ZoteroWrite)?;
                let update = Membership {
                    key: key.to_owned(),
                    version: item["version"].as_u64().ok_or(WriteProblem::ZoteroWrite)?,
                    collections,
                };
                if !update.collections.iter().all(|key| valid_key(key))
                    || items.insert(key.to_owned(), update).is_some()
                {
                    return Err(WriteProblem::ZoteroWrite.into());
                }
            }
        }
        Ok(items)
    }

    /// A receipt may outlive its reply. Reconcile by proposed key only,
    /// without resending a create or replacing anyone's later edits.
    fn read_collection(
        &self,
        library: Library,
        name: &str,
        receipt: &mut CollectionReceipt,
        cancel: &Cancellation,
    ) -> Result<bool, WriteError> {
        if !valid_key(&receipt.key) || !receipt.expected.iter().all(|key| valid_key(key)) {
            return Err(WriteProblem::ProposalUnreadable.into());
        }
        let path = format!("{}/collections/{}", self.prefix(library), receipt.key);
        let response = self.get(&path)?;
        if response.status().as_u16() == 404 {
            return Ok(false);
        }
        let found: Value = read_json(response)?;
        if found["key"] != receipt.key || found["data"]["name"] != name || !found["version"].is_u64() {
            return Err(WriteProblem::Changed.into());
        }
        let items = self.members(library, &receipt.expected, cancel)?;
        receipt.added = receipt
            .expected
            .iter()
            .filter(|key| {
                items
                    .get(*key)
                    .is_some_and(|item| item.collections.contains(&receipt.key))
            })
            .cloned()
            .collect();
        receipt.version = receipt.version.or_else(|| found["version"].as_u64());
        Ok(true)
    }

    fn collection_members(
        &self,
        writer: &DirectWriter,
        request: &CollectionRequest<'_>,
        report: &mut CollectionReport,
    ) -> Result<Vec<Membership>, WriteError> {
        let Destination::Zotero { library, zotero, .. } = request.destination else {
            return Err(WriteProblem::LibraryKind.into());
        };
        let links = writer.collection_links()?;
        let scoped = |citation: &Citation<'_>| {
            let (id, _, external) = citation.resolved?;
            let active = [id, external].into_iter().find(|item| &item.library == library);
            let linked = links.get(id);
            if active.zip(linked).is_some_and(|(a, b)| &a.key != b) {
                return None;
            }
            active
                .map(|item| &item.key)
                .or(linked)
                .filter(|k| valid_key(k))
                .cloned()
        };
        let mut seen = HashSet::new();
        let keys: Vec<_> = request
            .citations
            .iter()
            .filter_map(scoped)
            .filter(|k| seen.insert(k.clone()))
            .collect();
        let mut items = self.members(*zotero, &keys, request.cancel)?;
        seen.clear();
        let mut updates = Vec::new();
        for cite in request.citations {
            if let Some(key) = scoped(cite) {
                if let Some(update) = items.remove(&key) {
                    report.members.push(cite.label.into());
                    updates.push(update);
                    seen.insert(key);
                    continue;
                } else if seen.contains(&key) {
                    report.duplicates.push(cite.label.into());
                    continue;
                }
            }
            report.unresolved.push(cite.label.into());
        }
        Ok(updates)
    }

    fn collect(
        &self,
        writer: &DirectWriter,
        request: CollectionRequest<'_>,
        authorize: impl Fn() -> Result<Client, WriteError>,
    ) -> Result<CollectionReport, WriteError> {
        let CollectionRequest {
            destination,
            name,
            citations,
            confirm,
            cancel,
        } = request;
        let Destination::Zotero {
            library, zotero, route, ..
        } = destination
        else {
            return Err(WriteProblem::LibraryKind.into());
        };
        let scope = writer
            .target
            .map_or_else(|| format!("local/{}", library.as_str()), |target| target.to_string());
        let hash = Fingerprint::of_bytes(name.as_bytes());
        let source = Fingerprint::of_bytes(&serde_json::to_vec(&(destination, name, citations)).map_err(storage)?);
        let db = &writer.local.db;
        let mut report = CollectionReport {
            library: collection_library(
                *zotero,
                matches!(route, Route::Web { .. }),
                crate::catalogue::language(),
            ),
            existing: None,
            name: name.into(),
            members: vec![],
            duplicates: vec![],
            unresolved: vec![],
            confirm: None,
            receipt: None,
        };
        let save = |receipt: &CollectionReceipt, pending: bool| {
            db.execute(
                "INSERT INTO zotero_collections VALUES (?,?,?,?) ON CONFLICT(target,name_hash)
                        DO UPDATE SET receipt=excluded.receipt,pending=excluded.pending",
                params![
                    scope,
                    hash.as_str(),
                    serde_json::to_string(&(&source, receipt)).map_err(storage)?,
                    pending
                ],
            )
            .map_err(storage)?;
            Ok::<_, WriteError>(())
        };
        let previous = db
            .query_row(
                "SELECT receipt,pending FROM zotero_collections WHERE target=? AND name_hash=?",
                params![scope, hash.as_str()],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
            )
            .optional()
            .map_err(storage)?;
        let prefix = self.prefix(*zotero);
        if let Some((data, pending)) = previous {
            let (approved, mut receipt): (Fingerprint, CollectionReceipt) =
                serde_json::from_str(&data).map_err(storage)?;
            if approved != source || confirm.is_some_and(|token| token != &receipt.operation) {
                return Err(WriteProblem::Changed.into());
            }
            if pending && self.read_collection(*zotero, name, &mut receipt, cancel)? {
                save(&receipt, false)?;
            }
            report.receipt = Some(receipt);
            return Ok(report);
        }
        let version = self.library_version(*zotero)?;
        let mut updates = self.collection_members(writer, &request, &mut report)?;
        if updates.is_empty() {
            return if confirm.is_some() {
                Err(WriteProblem::Changed.into())
            } else {
                Ok(report)
            };
        }
        if let Some(existing) = self.collection(*zotero, name)? {
            if confirm.is_some() {
                return Err(WriteProblem::Changed.into());
            }
            report.existing = Some(existing);
            return Ok(report);
        }
        let token = Fingerprint::of_bytes(&serde_json::to_vec(&(&source, version, &updates)).map_err(storage)?);
        let Some(confirm) = confirm else {
            report.confirm = Some(token);
            return Ok(report);
        };
        if confirm != &token || &self.route != route {
            return Err(WriteProblem::Changed.into());
        }
        let key = key()?;
        let path = format!("{prefix}/collections");
        if self.get(&format!("{path}/{key}"))?.status().as_u16() != 404 {
            return Err(WriteProblem::KeyTaken.into());
        }
        for update in &mut updates {
            update.collections.push(key.clone());
        }
        let client = authorize()?;
        super::cancelled(cancel)?;
        let mut receipt = CollectionReceipt {
            key,
            version: None,
            operation: token,
            expected: updates.iter().map(|item| item.key.clone()).collect(),
            added: vec![],
        };
        save(&receipt, true)?;
        let result = client.create(
            &path,
            version,
            json!({"key":receipt.key,"version":0,"name":name,"parentCollection":false}),
        );
        match result {
            Ok((key, mut version)) if key == receipt.key => {
                receipt.version = Some(version);
                for batch in updates.chunks(50) {
                    save(&receipt, true)?;
                    let Ok(client) = authorize() else { break };
                    if cancel.is_cancelled() {
                        break;
                    }
                    let Ok((body, next)) = client.post_objects(&format!("{prefix}/items"), version, batch) else {
                        break;
                    };
                    version = next;
                    for (i, item) in batch.iter().enumerate() {
                        if let Some(key) = written_key(&body, i).filter(|key| item.key == *key) {
                            receipt.added.push(key.into());
                        }
                    }
                }
                save(&receipt, receipt.added.len() != receipt.expected.len())?;
            }
            Err(err)
                if matches!(
                    err.kind(),
                    WriteProblem::Changed | WriteProblem::ZoteroReadOnly | WriteProblem::ZoteroAuthorization
                ) =>
            {
                db.execute(
                    "DELETE FROM zotero_collections WHERE target=? AND name_hash=?",
                    params![scope, hash.as_str()],
                )
                .map_err(storage)?;
                return Err(err);
            }
            _ => (),
        }
        report.receipt = Some(receipt);
        Ok(report)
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

fn checksum(pdf: &Pdf) -> String {
    use md5::{Digest, Md5};
    ibis_core::contract::hex(&Md5::digest(&pdf.bytes))
}

fn storage_url(input: &str) -> bool {
    url::Url::parse(input).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && u.host_str().is_some_and(|host| {
                host.ends_with(".amazonaws.com") && host.split('.').any(|part| part == "s3" || part.starts_with("s3-"))
            })
    })
}

fn safe_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 64
        && token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

const ALPHABET: &[u8] = b"23456789ABCDEFGHIJKLMNPQRSTUVWXYZ";

pub(super) fn valid_key(key: &str) -> bool {
    key.len() == 8 && key.bytes().all(|byte| ALPHABET.contains(&byte))
}

pub(super) fn key() -> Result<String, WriteError> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|_| WriteProblem::NotSaved)?;
    Ok(bytes
        .into_iter()
        .map(|byte| char::from(ALPHABET[usize::from(byte & 31)]))
        .collect())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::{cell::RefCell, io::Read};

    pub(in crate::write) struct Request {
        line: String,
        pub(in crate::write) headers: std::collections::BTreeMap<String, String>,
        body: Vec<u8>,
    }

    impl Request {
        pub(in crate::write) fn json(&self) -> Value {
            serde_json::from_slice(&self.body).unwrap_or(Value::Null)
        }
    }

    /// A Zotero that answers each request with the next scripted reply,
    /// after `check` has looked at it.
    fn zotero(
        steps: usize,
        check: impl FnMut(usize, &Request, &str) -> (String, &'static str, u64, Value) + Send + 'static,
    ) -> (Client, impl FnOnce()) {
        script(
            Route::Local {
                server: "InventedServer".into(),
                profile: LibraryId::new("invented").unwrap(),
            },
            steps,
            check,
        )
    }

    pub(in crate::write) fn script(
        route: Route,
        steps: usize,
        mut check: impl FnMut(usize, &Request, &str) -> (String, &'static str, u64, Value) + Send + 'static,
    ) -> (Client, impl FnOnce()) {
        let web = matches!(route, Route::Web { .. });
        let client = Client {
            root: ROOT.into(),
            route,
            key: "a".repeat(32),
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

    pub(in crate::write) fn drawn_key(request: &Request) -> String {
        let path = request.line.split_whitespace().nth(1).unwrap();
        let key = path.rsplit('/').next().unwrap().to_owned();
        assert!(valid_key(&key));
        key
    }

    #[test]
    fn a_local_collection_preview_cannot_merge_or_create_an_empty_collection() {
        let dir = tempfile::tempdir().unwrap();
        let (client, done) = zotero(5, |step, _, _| {
            let (path, body) = match step {
                0 | 2 => ("items?format=versions&limit=1", json!({})),
                1 => ("items?itemKey=ABCD2345&limit=50", json!([])),
                3 => (
                    "items?itemKey=ABCD2345&limit=50",
                    json!([{"key":"ABCD2345","version":3,"data":{"collections":[]}}]),
                ),
                _ => (
                    "collections/top?limit=100&start=0",
                    json!([{"key":"EFGH6789","data":{"name":"Bay"}}]),
                ),
            };
            (format!("GET /api/users/0/{path}"), "200 OK", 4, body)
        });
        let writer = crate::library::store::LocalLibrary::direct_writer(
            &dir.path().join("settings.json"),
            &client,
            Library::User,
        )
        .unwrap();
        let item = ItemRef {
            library: LibraryId::new("invented").unwrap(),
            key: "ABCD2345".into(),
        };
        let destination = Destination::Zotero {
            library: item.library.clone(),
            zotero: Library::User,
            route: client.route.clone(),
            name: "Invented".into(),
        };
        let run = || {
            client
                .collect(
                    &writer,
                    CollectionRequest {
                        destination: &destination,
                        name: "Bay",
                        citations: &[Citation {
                            label: "tide",
                            resolved: Some((&item, &item.identity_digest(), &item)),
                        }],
                        confirm: None,
                        cancel: &Cancellation::default(),
                    },
                    || panic!("a preview cannot write"),
                )
                .unwrap()
        };
        let empty = run();
        assert_eq!(empty.unresolved, ["tide"]);
        assert!(empty.confirm.is_none());
        let existing = run();
        assert_eq!(existing.existing.as_deref(), Some("EFGH6789"));
        assert!(existing.confirm.is_none());
        done();
    }

    #[test]
    fn manuscript_collection_requires_the_reviewed_scope_and_reconciles_lost_replies() {
        use crate::library::store::LocalLibrary;
        for (lost, partial, steps, count) in [(false, false, 15, 2), (false, true, 17, 1), (true, false, 16, 0)] {
            let dir = tempfile::tempdir().unwrap();
            let settings = dir.path().join("settings.json");
            let library = LibraryId::new("invented").unwrap();
            let item = |key: &str| ItemRef {
                library: library.clone(),
                key: key.into(),
            };
            let local = ItemRef {
                library: LibraryId::new("local").unwrap(),
                key: "stable".into(),
            };
            let first = item("ABCD2345");
            let second = item("EFGH6789");
            let other = ItemRef {
                library: local.library.clone(),
                key: second.key.clone(),
            };
            let fingerprint = Fingerprint::of_bytes(b"edition");
            let citations = [
                ("tides", Some((&local, &first))),
                ("alias", Some((&local, &first))),
                ("tides", Some((&local, &first))),
                ("other library", Some((&other, &other))),
                ("missing", None),
                ("bay", Some((&second, &second))),
            ]
            .map(|(label, pair)| Citation {
                label,
                resolved: pair.map(|(id, handle)| (id, &fingerprint, handle)),
            });
            let mut collection = String::new();
            let (client, done) = script(Route::Web { account: 475 }, steps, move |step, req, _| {
                let path = "/api/groups/42";
                let previous = json!([{"key":"EFGH6789","version":2,"data":{"collections":[]}},
                    {"key":"ABCD2345","version":3,"data":{"collections":["JKLM2345"]}}]);
                match step {
                    0 | 3 | 6 | 9 => (
                        format!("GET {path}/items?format=versions&limit=1"),
                        "200 OK",
                        if step == 3 { 5 } else { 4 },
                        json!({}),
                    ),
                    1 | 4 | 7 | 10 => (
                        format!("GET {path}/items?itemKey=ABCD2345,EFGH6789&limit=50"),
                        "200 OK",
                        4,
                        previous,
                    ),
                    2 | 5 | 8 | 11 => (
                        format!("GET {path}/collections/top?limit=100&start=0"),
                        "200 OK",
                        4,
                        json!([]),
                    ),
                    12 => {
                        collection = drawn_key(req);
                        (
                            format!("GET {path}/collections/{collection}"),
                            "404 Not Found",
                            4,
                            Value::Null,
                        )
                    }
                    13 => {
                        assert_eq!(req.headers["if-unmodified-since-version"], "4");
                        assert_eq!(
                            req.json(),
                            json!([{"key":collection,"name":"Bay","version":0,"parentCollection":false}])
                        );
                        (
                            format!("POST {path}/collections"),
                            if lost { "drop" } else { "200 OK" },
                            5,
                            json!({"successful":{"0":{"key":collection}}}),
                        )
                    }
                    14 if !lost => {
                        assert_eq!(req.headers["if-unmodified-since-version"], "5");
                        assert_eq!(
                            req.json(),
                            json!([{"key":"ABCD2345","version":3,"collections":["JKLM2345",collection]},
                                                       {"key":"EFGH6789","version":2,"collections":[collection]}])
                        );
                        let mut body = json!({"successful":{"0":{"key":"ABCD2345"},"1":{"key":"EFGH6789"}}});
                        if partial {
                            body["failed"] = json!({"1":{"code":412}});
                        }
                        (format!("POST {path}/items"), "200 OK", 6, body)
                    }
                    14 | 15 if step == 14 || !lost => (
                        format!("GET {path}/collections/{collection}"),
                        "200 OK",
                        5,
                        json!({"key":collection,"version":5,"data":{"name":"Bay"}}),
                    ),
                    _ => {
                        let mut page = previous;
                        if partial {
                            page[1]["data"]["collections"] = json!([collection]);
                        }
                        (
                            format!("GET {path}/items?itemKey=ABCD2345,EFGH6789&limit=50"),
                            "200 OK",
                            6,
                            page,
                        )
                    }
                }
            });
            let destination = Destination::Zotero {
                library: library.clone(),
                zotero: Library::Group(42),
                route: client.route.clone(),
                name: "Invented group".into(),
            };
            let cancel = crate::Cancellation::default();
            let run = |confirm: Option<&Fingerprint>, cites: &[Citation]| {
                let writer = LocalLibrary::direct_writer(&settings, &client, Library::Group(42))?;
                client.collect(
                    &writer,
                    CollectionRequest {
                        destination: &destination,
                        name: "Bay",
                        citations: cites,
                        confirm,
                        cancel: &cancel,
                    },
                    || Ok(client.clone()),
                )
            };
            let preview = run(None, &citations).unwrap();
            assert_eq!(preview.members, ["tides", "bay"]);
            assert_eq!(preview.duplicates, ["alias", "tides"]);
            assert_eq!(preview.unresolved, ["other library", "missing"]);
            let token = preview.confirm.as_ref().unwrap();
            assert_eq!(run(Some(token), &citations).unwrap_err().kind(), WriteProblem::Changed);
            let mut changed = citations;
            changed[0].label = "edited";
            assert_eq!(run(Some(token), &changed).unwrap_err().kind(), WriteProblem::Changed);
            changed[0].label = "tides";
            let receipt = run(Some(token), &changed).unwrap().receipt.unwrap();
            assert_eq!(receipt.version, (!lost).then_some(5));
            assert_eq!(receipt.added.len(), count);
            let recovered = run(Some(token), &changed).unwrap().receipt.unwrap();
            assert_eq!(recovered.key, receipt.key);
            assert_eq!(recovered.version, Some(5));
            assert_eq!(recovered.added, receipt.added);
            done();
            assert!(
                run(None, &changed[1..]).is_err(),
                "a second manuscript must not inherit the first receipt"
            );
        }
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
        // Only the route and receipt go in the review journal. The
        // reusable key belongs to the native store and authenticated client.
        let receipt = plan.receipt(&client).unwrap();
        let journal = serde_json::to_string(&(&client.route, &receipt)).unwrap();
        assert!(!journal.contains(&client.key));
        let Receipt::Zotero {
            key,
            version,
            attachment: None,
            attachment_version: None,
        } = receipt
        else {
            panic!("Zotero receipt")
        };
        let made = client.add(plan, &key, None).unwrap();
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
        } = plan.receipt(&client).unwrap()
        else {
            panic!("the receipt names the attachment")
        };
        let made = client.add(plan, &key, Some(&attachment)).unwrap();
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
        use ibis_core::contract::write::{WriteLookup, WriteStatus};
        let temp = tempfile::tempdir().unwrap();
        let settings = temp.path().join("settings.json");
        let store = Proposals::beside(&settings);
        let deliveries = crate::delivered::Deliveries::beside(&settings);
        let _lock = store.lock().unwrap();
        let (client, worker) = zotero(3, |step, _, _| {
            let (status, body) = match step {
                0 => ("404 Not Found", Value::Null),
                1 => (
                    "200 OK",
                    json!({"key":"ABCD2345","version":8,"data":{"title":"Someone else's book"}}),
                ),
                _ => ("200 OK", json!({"key":"ABCD2345","version":7,"data":{"title":"A map"}})),
            };
            ("GET /api/users/0/items/ABCD2345".into(), status, 8, body)
        });
        let target = Destination::Zotero {
            library: ibis_core::contract::LibraryId::new("invented").unwrap(),
            zotero: Library::User,
            route: client.route.clone(),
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
        let proposal = store.create(proposal, vec![]).unwrap();
        let mut lookup = WriteLookup {
            operation: proposal.id.clone(),
            session: Some("invented".into()),
        };
        deliveries
            .record(proposal.outcome().unwrap(), lookup.session.as_deref(), true)
            .unwrap();
        for status in [Status::Writing, Status::Writing, Status::Kept] {
            let recovered = store.recover(store.list().unwrap(), &settings, &client.root).unwrap();
            assert_eq!(recovered[0].status, status);
            assert_eq!(deliveries.lookup(&lookup).unwrap(), recovered[0].outcome());
        }
        assert_eq!(
            deliveries.lookup(&lookup).unwrap().unwrap().status,
            WriteStatus::Committed
        );
        lookup.session = None;
        assert!(deliveries.lookup(&lookup).unwrap().is_none());
        worker();
    }

    #[test]
    fn signed_pdf_uploads_reject_redirect_hosts_and_plaintext() {
        assert!(storage_url("https://s3.amazonaws.com/zotero/fiction"));
        for url in [
            "https://s3.amazonaws.com.invalid/test",
            "http://s3.amazonaws.com/file",
            "https://s3.amazonaws.com@elsewhere.invalid/path",
            "https://api.zotero.org/file",
        ] {
            assert!(!storage_url(url));
        }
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
