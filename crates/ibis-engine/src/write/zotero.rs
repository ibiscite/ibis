//! The desktop and web APIs share the same checks and write protocol.
//! Keep grants, upload destinations and version spaces strictly separate.

use super::{AddedTo, Destination, MARKER, WriteError, WriteProblem};
use crate::Cancellation;
use crate::logbook::{self, Logbook, Permit};
use crate::online::http::Http;
use ibis_core::citable::CitableFields;
use ibis_core::contract::change::{ChangePresentation, ChangeSet};
use ibis_core::contract::write::{Became, Claim};
use ibis_core::contract::{ErrorCode, Fingerprint, ItemRef, LibraryId};
use ibis_core::zotero::{Library, WebLibrary};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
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
    permit: Option<Permit>,
    root: String,
    pub(super) route: Route,
    key: String,
    /// For zotero.org, where Online actions can go off between two requests.
    settings: Option<PathBuf>,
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
    /// The version of the PDF's item. It is there without its file when that didn't arrive.
    pub attachment_version: Option<u64>,
    pub pdf_saved: bool,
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
        item_change_set(name, confirm)
    }

    // Draw the key locally. Ask Zotero if it is free only after the yes.
    pub(super) fn for_question(&mut self, shown: Option<&str>) -> Result<(), WriteError> {
        let chosen = match shown {
            Some(text) => {
                let item: Value = serde_json::from_str(text).map_err(|_| WriteProblem::Changed)?;
                item["key"]
                    .as_str()
                    .filter(|k| valid_key(k))
                    .ok_or(WriteProblem::Changed)?
                    .to_owned()
            }
            None => key()?,
        };
        self.item["key"] = json!(chosen);
        self.item["version"] = json!(0);
        self.item["tags"] = json!([{"tag": MARKER}]);
        // The collection may only get its ID when created.
        self.item["collections"] = json!([MARKER]);
        Ok(())
    }

    pub(super) fn contents(&self) -> String {
        serde_json::to_string_pretty(&self.item).unwrap_or_default()
    }

    /// The keys this addition takes: those `tried` kept for it, or free ones.
    pub(super) fn receipt(&self, client: &Client, tried: Option<AddedTo>) -> Result<AddedTo, WriteError> {
        let steps = if self.marked && self.collection.is_none() { 2 } else { 1 };
        let version = self.version.checked_add(steps).ok_or(WriteProblem::ZoteroWrite)?;
        let (key, attachment) = match tried {
            Some(AddedTo::Zotero { key, attachment, .. }) => (Some(key), attachment),
            _ => (None, None),
        };
        let chosen = self.item["key"].as_str();
        let key = match key {
            Some(key) if chosen.is_some_and(|shown| shown != key) => return Err(WriteProblem::Changed.into()),
            Some(key) => key,
            None => client.free_key(self.library, chosen)?,
        };
        Ok(AddedTo::Zotero {
            key,
            version,
            attachment: self
                .pdf
                .as_ref()
                .map(|_| attachment.map_or_else(|| client.free_key(self.library, None), Ok))
                .transpose()?,
            attachment_version: None,
        })
    }

    /// `tried`, if its item never reached Zotero. Its key is used again: Zotero
    /// makes one item of a key, even when the first try arrives after all.
    pub(super) fn untaken(&self, client: &Client, tried: AddedTo) -> Result<Option<AddedTo>, WriteError> {
        let AddedTo::Zotero { key, .. } = &tried else {
            return Ok(None);
        };
        match client.item_version(self.library, key)? {
            None => Ok(Some(tried)),
            Some(_) => Err(WriteProblem::AlreadyInLibrary.into()),
        }
    }

    /// Whether Zotero has the item `receipt` names as Ibis wrote it.
    pub(super) fn unchanged(&self, client: &Client, receipt: &AddedTo) -> Result<bool, WriteError> {
        let AddedTo::Zotero { key, version, .. } = receipt else {
            return Ok(false);
        };
        Ok(client.item_version(self.library, key)? == Some(*version))
    }
}

/// A new Zotero item as one added entry, each field it sets as an addition.
/// The new item is shown in words beside this, never as the fields Zotero gets.
fn item_change_set(name: &str, confirm: Fingerprint) -> ChangeSet {
    let words = |id: &str| crate::catalogue::counted(id, &[], &[("count", 1)]).unwrap_or_default();
    ChangeSet {
        presentation: ChangePresentation::Inline,
        file: name.to_owned(),
        summary: words("bib-change-to-add"),
        apply: words("bib-change-apply"),
        destructive: false,
        entries: vec![],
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
    let response = agent().get(root).call().map_err(|error| match error {
        // Open but silent. Asking for permission would not help.
        ureq::Error::Timeout(_) => WriteError::silent(),
        _ => WriteProblem::ZoteroAuthorization.into(),
    })?;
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

pub(crate) fn authorized() -> bool {
    if cfg!(test) || crate::settings::test_profile() {
        return false;
    }
    server_id(&default_root())
        .and_then(|server| local_key(&server))
        .is_ok_and(|key| key.is_some())
}

/// How long Zotero's question may stay open. Its window can be behind others.
const ANSWER: Duration = Duration::from_secs(300);

/// Open Zotero's own question without waiting for its answer. Only something
/// the person pressed asks: an AI app's addition never does.
pub(crate) fn ask() -> Result<(), WriteError> {
    static ASKING: AtomicBool = AtomicBool::new(false);
    #[cfg(test)]
    if tests::asked() {
        return Ok(());
    }
    if cfg!(test) || crate::settings::test_profile() {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
    let root = default_root();
    let server = server_id(&root)?;
    if ASKING.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let asking = std::thread::Builder::new()
        .name("ibis-zotero-question".into())
        .spawn(move || {
            let _ = answered(&root, &server);
            ASKING.store(false, Ordering::Release);
        });
    asking.map(drop).map_err(|_| {
        ASKING.store(false, Ordering::Release);
        WriteProblem::ZoteroAuthorization.into()
    })
}

/// Why something the person pressed was refused, in the app's words. Every
/// window says it through here, so that a save Zotero doesn't allow yet
/// always has Zotero ask.
pub(crate) fn said(language: ibis_core::contract::Language, problem: &ibis_core::contract::Problem) -> String {
    if problem.code == "zotero-authorization" && ask().is_ok() {
        return crate::catalogue::say(language, "picker-zotero-asks", &[]);
    }
    crate::catalogue::message_in(language, &problem.info.message, crate::catalogue::Audience::App)
}

/// Only the person's Settings action waits for Zotero's answer.
pub(super) fn authorize() -> Result<(), WriteError> {
    if cfg!(test) || crate::settings::test_profile() {
        return Err(WriteProblem::ZoteroAuthorization.into());
    }
    let root = default_root();
    answered(&root, &server_id(&root)?)
}

/// Ask, and keep the key Zotero gives once the person chose Always Allow.
fn answered(root: &str, server: &str) -> Result<(), WriteError> {
    let response = agent()
        .post(format!("{root}local/authorize"))
        .config()
        .timeout_global(Some(ANSWER))
        .build()
        .header(SERVER, server)
        .header("Content-Type", "application/json")
        .send(br#"{"appName":"Ibis"}"#.as_slice())
        .map_err(|_| WriteProblem::ZoteroAuthorization)?;
    if response.status().as_u16() != 200 || header(&response, SERVER) != Some(server) {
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
    #[cfg(test)]
    if let Some(client) = tests::served(route) {
        return if tests::allowed() {
            Ok(client)
        } else {
            Err(WriteProblem::ZoteroAuthorization.into())
        };
    }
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
                return Err(WriteProblem::ZoteroKey.into());
            }
            ("https://api.zotero.org/".into(), key)
        }
    };
    Ok(Client {
        permit: None,
        root,
        route: route.clone(),
        key,
        settings: matches!(route, Route::Web { .. }).then(|| settings.to_owned()),
    })
}

/// [`Client::item_version`] of an addition Ibis lost the reply to.
pub(super) fn existing(
    settings: &Path,
    root: &str,
    route: &Route,
    library: Library,
    key: &str,
) -> Result<Option<u64>, WriteError> {
    let client = match route {
        Route::Local { .. } => Client {
            permit: None,
            root: root.into(),
            route: route.clone(),
            key: String::new(),
            settings: None,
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

/// The Zotero app sets fields in the order they come, and refuses a file name
/// before the link mode. A [`Value`] would sort them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewAttachment<'a> {
    key: &'a str,
    version: u64,
    item_type: &'a str,
    parent_item: &'a str,
    link_mode: &'a str,
    title: &'a str,
    content_type: &'a str,
    filename: &'a str,
}

impl Client {
    pub(super) fn allowed(&self, permit: &Permit, library: &LibraryId, back: bool) -> Result<Self, WriteError> {
        if permit.document
            != (logbook::Document::Zotero {
                library: library.clone(),
            })
            || permit.back != back
        {
            return Err(WriteProblem::Changed.into());
        }
        permit.check()?;
        Ok(Self {
            permit: Some(permit.clone()),
            ..self.clone()
        })
    }

    fn check(&self) -> Result<(), WriteError> {
        self.permit.as_ref().ok_or(WriteProblem::Invalid)?.check()
    }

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
        citation_key: Option<&str>,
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
        // The Zotero app has no `items/new`; only zotero.org does.
        let known: Vec<Value> = read_json(self.get(&format!("itemTypeFields?itemType={item_type}"))?)?;
        let takes = |name: &str| known.iter().any(|field| field["field"] == name);
        if known.is_empty() {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        if fields.contains_key("wikidata") && !takes("extra") {
            return Err(WriteError::about("wikidata"));
        }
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
        // Under what Zotero has no field for: the original date, the court.
        let mut extra: Vec<String> = item_fields
            .get("extra")
            .and_then(Value::as_str)
            .map_or_else(Vec::new, |text| text.lines().map(str::to_owned).collect());
        for (source, name) in [("DOI", "DOI"), ("ISBN", "ISBN"), ("PMID", "PMID"), ("PMCID", "PMCID")] {
            let stated = |line: &String| line.split_once(':').is_some_and(|(label, _)| label == name);
            if !takes(name)
                && !extra.iter().any(stated)
                && let Some(value) = fields.get(source).and_then(Value::as_str)
            {
                extra.push(format!("{name}: {value}"));
            }
        }
        if !takes("originalDate")
            && let Some(date) = item_fields.get("originalDate").and_then(Value::as_str)
        {
            extra.push(format!("original-date: {date}"));
        }
        // Zotero has a field for it since version 8. Before, Better BibTeX reads
        // it from Extra, and Zotero moves it from there when it is updated.
        match citation_key {
            Some(key) if takes("citationKey") => {
                item_fields.insert("citationKey".into(), json!(key));
            }
            Some(key) => extra.push(format!("Citation Key: {key}")),
            None => {}
        }
        item_fields.retain(|name, _| matches!(name.as_str(), "itemType" | "creators") || takes(name));
        if !extra.is_empty() && takes("extra") {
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

    fn free_key(&self, library: Library, chosen: Option<&str>) -> Result<String, WriteError> {
        let key = chosen.map_or_else(key, |k| Ok(k.to_owned()))?;
        if self.item_version(library, &key)?.is_some() {
            return Err(WriteProblem::KeyTaken.into());
        }
        Ok(key)
    }

    pub(super) fn add(
        &self,
        book: &Logbook,
        mut plan: Plan,
        proposal: &super::ReferenceRequest,
        group: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<Made, WriteError> {
        let Some(AddedTo::Zotero { key, attachment, .. }) = &proposal.receipt else {
            return Err(WriteProblem::Invalid.into());
        };
        if self.route != plan.route || !valid_key(key) || plan.pdf.is_some() != attachment.is_some() {
            return Err(WriteProblem::Changed.into());
        }
        let library = proposal.target.library();
        let mark = plan.preview(proposal.target.name()).confirm;
        let request = |spot: &str| logbook::zotero::step(library, spot, mark.clone(), None, None);
        let mut steps = Vec::new();
        if plan.marked && plan.collection.is_none() {
            steps.push(request(MARKER));
        }
        let item = steps.len();
        steps.push(logbook::zotero::step(
            library,
            key,
            mark.clone(),
            Some(&logbook::zotero::addition(proposal)?),
            group,
        ));
        if let Some(child) = attachment {
            steps.extend([
                request(child),
                request(&format!("{child}/file")),
                request(&format!("{child}/upload")),
                request(&format!("{child}/register")),
            ]);
        }
        let action = if group.is_some() {
            ("import", "home-local-import")
        } else {
            ("add-reference", "home-add-reference")
        };
        let mut change = super::bib::plan(action, steps)?;
        proposal.answer(&mut change);
        change.undo = logbook::Undo::Item { step: item };
        let prefix = self.prefix(plan.library);
        plan.item["key"] = json!(key);
        plan.item["version"] = json!(0);
        book.requests(change, |requests| {
            let mut write = Sending {
                requests,
                client: self,
                library,
                online: Http::shared().allowing(cancel, BTreeSet::new(), self.settings.as_deref()),
            };
            if plan.marked {
                let collection = match plan.collection {
                    Some(key) => key,
                    None => {
                        let (key, version) = write.next(|client| {
                            client.create(
                                &format!("{prefix}/collections"),
                                plan.version,
                                json!({"name":MARKER, "parentCollection":false}),
                            )
                        })?;
                        plan.version = version;
                        key
                    }
                };
                plan.item["tags"] = json!([{"tag": MARKER}]);
                plan.item["collections"] = json!([collection]);
            }
            let version = write.next(|client| {
                let (made, version) = client.create(&format!("{prefix}/items"), plan.version, plan.item)?;
                if &made != key {
                    return Err(WriteProblem::ZoteroWrite.into());
                }
                Ok(version)
            })?;
            // The parent exists even when its attachment fails.
            let mut made = Made {
                version,
                attachment_version: None,
                pdf_saved: false,
            };
            if let Some((pdf, child)) = plan.pdf.zip(attachment.as_deref())
                && let Ok(empty) = write.attach(&prefix, key, child, version, &pdf)
            {
                let filled = write.fill(&prefix, child, empty, &pdf);
                made.pdf_saved = filled.is_ok();
                made.attachment_version = Some(filled.unwrap_or(empty));
            }
            Ok(made)
        })
    }
}

struct Sending<'a, 'b> {
    requests: &'a mut logbook::zotero::Requests<'b>,
    client: &'a Client,
    library: &'a LibraryId,
    online: Http,
}

impl Sending<'_, '_> {
    fn next<T>(&mut self, send: impl FnOnce(&Client) -> Result<T, WriteError>) -> Result<T, WriteError> {
        let online = &self.online;
        self.requests.next(|permit| {
            stopped(online)?;
            send(&self.client.allowed(permit, self.library, false)?)
        })
    }

    fn attach(&mut self, library: &str, parent: &str, key: &str, version: u64, pdf: &Pdf) -> Result<u64, WriteError> {
        let item = NewAttachment {
            key,
            version: 0,
            item_type: "attachment",
            parent_item: parent,
            link_mode: "imported_file",
            title: &pdf.title,
            content_type: "application/pdf",
            filename: &pdf.title,
        };
        self.next(|client| {
            let (created, version) = client.create(&format!("{library}/items"), version, item)?;
            if created != key {
                return Err(WriteProblem::ZoteroWrite.into());
            }
            Ok(version)
        })
    }

    /// Send the file of the attachment `key`, which is empty at `version`.
    fn fill(&mut self, library: &str, key: &str, version: u64, pdf: &Pdf) -> Result<u64, WriteError> {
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
        let upload: Value = self.next(|client| {
            let response = client.post_form(&file, &form)?;
            if response.status().as_u16() != 200 || !client.pinned(&response) {
                return Err(client.status(&response).into());
            }
            read_json(response)
        })?;
        if upload["exists"] == 1 {
            return Ok(version);
        }
        let text = |name: &str| upload[name].as_str().ok_or(WriteProblem::ZoteroWrite);
        let (url, upload_key) = (text("url")?, text("uploadKey")?);
        let online = self.online.clone();
        self.next(|client| {
            let send = client.agent().post(url);
            let send = match &client.route {
                Route::Local { .. }
                    if url
                        .strip_prefix(&format!("{}local/uploads/", client.root))
                        .is_some_and(safe_token) =>
                {
                    client.headers(send, true)
                }
                // The signed storage request must never carry the API key.
                Route::Web { .. } if storage_url(url) => send,
                _ => return Err(WriteProblem::ZoteroWrite.into()),
            };
            let prefix = upload["prefix"].as_str().unwrap_or_default().as_bytes();
            let suffix = upload["suffix"].as_str().unwrap_or_default().as_bytes();
            let body = prefix.chain(pdf.bytes.as_slice()).chain(suffix);
            let size = (prefix.len() + pdf.bytes.len() + suffix.len()) as u64;
            let send = send.header("Content-Type", text("contentType").unwrap_or("application/pdf"));
            client.check()?;
            let sent = online.upload(send, body, size, upload_time(size)).map_err(|_| {
                let stop = stopped(&online).err();
                stop.unwrap_or_else(|| WriteProblem::ZoteroWrite.into())
            })?;
            if sent.status().as_u16() != 201 {
                return Err(WriteProblem::ZoteroWrite.into());
            }
            Ok(())
        })?;
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("upload", upload_key)
            .finish();
        self.next(|client| {
            let registered = client.post_form(&file, &form).and_then(|registered| {
                if registered.status().as_u16() != 204 || !client.pinned(&registered) {
                    return Err(client.status(&registered).into());
                }
                header(&registered, LAST_VERSION)
                    .and_then(|version| version.parse().ok())
                    .ok_or_else(|| WriteProblem::ZoteroWrite.into())
            });
            // The answer can get lost after Zotero took the file, so ask what it has.
            registered.or_else(|why| client.holds(library, key, &md5).ok_or(why))
        })
    }
}

/// Five minutes, and more for a file that a slow line can't send in that time.
fn upload_time(size: u64) -> Duration {
    Duration::from_secs(300 + size / (40 * 1024))
}

/// Why nothing more may be sent: the person stopped it, or turned Online actions off.
fn stopped(online: &Http) -> Result<(), WriteError> {
    match online.stopped() {
        None => Ok(()),
        Some(error) if error.code == ErrorCode::Cancelled => Err(WriteProblem::Cancelled.into()),
        Some(_) => Err(WriteProblem::LookupOff.into()),
    }
}

impl Client {
    fn post_form(&self, path: &str, form: &str) -> Result<Response<Body>, WriteError> {
        self.check()?;
        self.headers(self.agent().post(format!("{}{path}", self.root)), true)
            .header("If-None-Match", "*")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send(form.as_bytes())
            .map_err(|error| self.unanswered(&error))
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
            return Err(WriteProblem::UnknownReference.into());
        }
        let item: Value = read_json(current)?;
        if matches!(item["data"]["deleted"], Value::Bool(true)) || item["data"]["deleted"] == 1 {
            return Err(WriteProblem::UnknownReference.into());
        }
        let children: Vec<Value> = read_json(self.get(&format!("{path}/children?limit=2"))?)?;
        if item["version"].as_u64() != Some(version) {
            return Err(WriteProblem::Changed.into());
        }
        if let Some((child_key, child_version)) = checked_child(&children, attachment)? {
            self.trash(&format!("{}/items/{child_key}", self.prefix(library)), child_version)?;
        }
        self.patch(&path, version, &json!({"deleted": 1}))
    }

    /// The version of an item without a citation key, for [`Client::set_citation_key`].
    /// One that has a key by now, anywhere the reader finds one, is refused.
    pub(super) fn keyless_version(&self, library: Library, item: &str) -> Result<u64, WriteError> {
        if !valid_key(item) {
            return Err(WriteProblem::Invalid.into());
        }
        let path = format!("{}/items/{item}", self.prefix(library));
        let current = self.get(&path)?;
        if current.status().as_u16() == 404 {
            return Err(WriteProblem::UnknownReference.into());
        }
        let current: Value = read_json(current)?;
        let data = &current["data"];
        let text = |name: &str| data[name].as_str().unwrap_or_default();
        let stated = ibis_sources::zotero::states_citation_key(text("citationKey"), text("extra"));
        if data["deleted"] == true || data["deleted"] == 1 || stated {
            return Err(WriteProblem::Changed.into());
        }
        Ok(current["version"].as_u64().ok_or(WriteProblem::ZoteroWrite)?)
    }

    /// Fill an item's Citation Key field while the item is still at `version`.
    pub(super) fn set_citation_key(
        &self,
        library: Library,
        item: &str,
        version: u64,
        key: &str,
    ) -> Result<(), WriteError> {
        if !valid_key(item) || !ibis_core::contract::usable_citation_key(key) {
            return Err(WriteProblem::Invalid.into());
        }
        let path = format!("{}/items/{item}", self.prefix(library));
        self.patch(&path, version, &json!({"citationKey": key}))
    }

    fn trash(&self, path: &str, version: u64) -> Result<(), WriteError> {
        match self.patch(path, version, &json!({"deleted": 1})) {
            Err(error) if error.kind == WriteProblem::UnknownReference => Ok(()),
            done => done,
        }
    }

    fn patch(&self, path: &str, version: u64, change: &Value) -> Result<(), WriteError> {
        self.check()?;
        let response = self
            .headers(self.agent().patch(format!("{}{path}", self.root)), true)
            .header(VERSION, version.to_string())
            .header("Content-Type", "application/json")
            .send(change.to_string().as_bytes())
            .map_err(|error| self.unanswered(&error))?;
        match response.status().as_u16() {
            204 if self.pinned(&response) => Ok(()),
            404 if self.pinned(&response) => Err(WriteProblem::UnknownReference.into()),
            status => Err(refused(status, path).unwrap_or_else(|| self.status(&response)).into()),
        }
    }

    fn create(&self, path: &str, version: u64, object: impl Serialize) -> Result<(String, u64), WriteError> {
        let (body, version) = self.post_objects(path, version, &[object])?;
        Ok((
            written_key(&body, 0).ok_or(WriteProblem::ZoteroWrite)?.to_owned(),
            version,
        ))
    }

    fn post_objects(&self, path: &str, version: u64, objects: &[impl Serialize]) -> Result<(Value, u64), WriteError> {
        let bytes = serde_json::to_vec(objects).map_err(|_| WriteProblem::Invalid)?;
        self.check()?;
        let response = self
            .headers(self.agent().post(format!("{}{path}", self.root)), true)
            .header(VERSION, version.to_string())
            .header("Content-Type", "application/json")
            .send(bytes.as_slice())
            .map_err(|error| self.unanswered(&error))?;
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
            return tests::hasty().unwrap_or_else(agent);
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

    /// `key`'s version, none when Zotero has no such item, and
    /// [`WriteProblem::Changed`] when it is in the bin.
    pub(super) fn item_version(&self, library: Library, key: &str) -> Result<Option<u64>, WriteError> {
        if !valid_key(key) {
            return Err(WriteProblem::Invalid.into());
        }
        let response = self.get(&format!("{}/items/{key}", self.prefix(library)))?;
        if response.status().as_u16() == 404 {
            return Ok(None);
        }
        let item: Value = read_json(response)?;
        let version = item["version"].as_u64().filter(|_| item["key"] == key);
        let version = version.ok_or(WriteProblem::ZoteroWrite)?;
        if item["data"]["deleted"] == true || item["data"]["deleted"] == 1 {
            return Err(WriteProblem::Changed.into());
        }
        Ok(Some(version))
    }

    /// The item that already has this DOI. Search results are candidates only.
    /// Reject ambiguous or truncated answers instead of guessing from a title.
    pub(super) fn lookup(&self, library: Library, fields: &Map<String, Value>) -> Result<Option<String>, WriteError> {
        let doi = |s: &str| ibis_core::identifier::public_doi(s).map(|id| id.to_ascii_lowercase());
        let Some(wanted) = fields
            .get("DOI")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        else {
            return Ok(None);
        };
        let wanted = doi(wanted).ok_or(WriteProblem::Invalid)?;
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", &wanted)
            .finish();
        let mut found: Option<String> = None;
        for offset in (0..10000).step_by(100) {
            let response = self.get(&format!(
                "{}/items/top?{query}&qmode=everything&limit=100&start={offset}",
                self.prefix(library)
            ))?;
            let total = header(&response, "Total-Results").and_then(|s| s.parse::<usize>().ok());
            let items: Vec<Value> = read_json(response)?;
            for item in &items {
                let data = &item["data"];
                let remote = data["DOI"]
                    .as_str()
                    .and_then(doi)
                    .or_else(|| data["extra"].as_str()?.lines().find_map(doi));
                if remote.as_ref() != Some(&wanted) {
                    continue;
                }
                let key = item["key"]
                    .as_str()
                    .filter(|key| valid_key(key))
                    .ok_or(WriteProblem::ZoteroWrite)?;
                if data["deleted"] == true
                    || data["deleted"] == 1
                    || found.replace(key.to_owned()).is_some_and(|old| old != key)
                {
                    return Err(WriteProblem::Repeated.into());
                }
            }
            if items.len() < 100 {
                if total.is_some_and(|n| n > offset + items.len()) {
                    return Err(WriteProblem::ZoteroWrite.into());
                }
                return Ok(found);
            }
        }
        Err(WriteProblem::TooLarge.into())
    }

    fn get(&self, path: &str) -> Result<Response<Body>, WriteError> {
        let response = self
            .headers(self.agent().get(format!("{}{path}", self.root)), false)
            .header("Accept", "application/json")
            .call()
            .map_err(|error| self.unanswered(&error))?;
        if !self.pinned(&response) || !matches!(response.status().as_u16(), 200 | 404) {
            return Err(self.status(&response).into());
        }
        Ok(response)
    }

    /// The version of the attachment `key`, if it holds the file with this checksum.
    fn holds(&self, library: &str, key: &str, md5: &str) -> Option<u64> {
        let item: Value = read_json(self.get(&format!("{library}/items/{key}")).ok()?).ok()?;
        let same = item["key"] == key && item["data"]["md5"] == md5;
        item["version"].as_u64().filter(|_| same)
    }

    fn unanswered(&self, error: &ureq::Error) -> WriteError {
        match (error, &self.route) {
            (ureq::Error::Timeout(_), Route::Local { .. }) => WriteError::silent(),
            _ => WriteProblem::ZoteroWrite.into(),
        }
    }

    fn status(&self, response: &Response<Body>) -> WriteProblem {
        match response.status().as_u16() {
            401 | 403 if matches!(self.route, Route::Web { .. }) => WriteProblem::ZoteroKey,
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
    /// What takes the collection back, once it was made.
    pub(crate) fn undo(&self) -> Option<&Fingerprint> {
        self.receipt
            .as_ref()
            .filter(|r| r.version.is_some())
            .map(|receipt| &receipt.operation)
    }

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
        let mut lines = crate::catalogue::collection(language, self);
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

/// Where collections are noted. The caller has Zotero's turn, so a second window
/// or app can't send the same change.
struct DirectWriter {
    book: Logbook,
    /// The library's own address, or `None` for the personal library of a
    /// Zotero on this computer, which names no account.
    target: Option<WebLibrary>,
}

impl DirectWriter {
    fn new(settings: &Path, client: &Client, library: Library) -> Self {
        let target = match (library, &client.route) {
            (Library::Group(id), _) => Some(WebLibrary::Group(id)),
            (Library::User, Route::Web { account }) => Some(WebLibrary::User(*account)),
            (Library::User, Route::Local { .. }) => None,
        };
        Self {
            book: Logbook::beside(settings),
            target,
        }
    }
}

/// The planned collection key and the last membership receipt from Zotero.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Collected {
    pub library: LibraryId,
    target: String,
    name: Fingerprint,
    source: Fingerprint,
    pub receipt: CollectionReceipt,
    pub pending: bool,
}

fn storage(_: impl std::fmt::Debug) -> WriteError {
    WriteProblem::NotSaved.into()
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
        let destination = self.add_destination(&settings, Some(library))?;
        let Destination::Zotero { zotero, ref route, .. } = destination else {
            return Err(WriteProblem::CollectionNeedsZotero.into());
        };
        let authorize = || connect(&settings, &self.zotero_root(), route, zotero);
        let client = authorize()?;
        let _turn = self.project_store()?.lock_zotero()?.only_zotero();
        let writer = DirectWriter::new(&settings, &client, zotero);
        let request = CollectionRequest {
            destination: &destination,
            name,
            citations,
            confirm,
            cancel,
        };
        client.collect(&writer, request, authorize)
    }

    /// Move the collection `operation` made to Zotero's trash. Its items stay.
    /// `None` when no collection here was made by it.
    pub(crate) fn undo_collection(&self, operation: &Fingerprint) -> Result<Option<Claim>, WriteError> {
        let settings = self.write_settings()?;
        let _turn = self.project_store()?.lock_zotero()?.only_zotero();
        let book = Logbook::beside(&settings);
        let Some((id, made)) = book.collection(|one| &one.receipt.operation == operation)? else {
            return Ok(None);
        };
        let destination = self.zotero_destination(&settings, Some(&made.library))?;
        let Destination::Zotero { zotero, route, .. } = destination else {
            return Err(WriteProblem::LibraryKind.into());
        };
        let client = connect(&settings, &self.zotero_root(), &route, zotero)?;
        let writer = DirectWriter::new(&settings, &client, zotero);
        client.uncollect(&writer, zotero, &id, &made).map(Some)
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
            // Without `top` the Zotero app adds each item's PDFs, notes and highlights.
            let path = format!(
                "{}/items/top?itemKey={}&limit=50",
                self.prefix(library),
                batch.join(",")
            );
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

    /// None only once the collection is gone or in the trash.
    fn standing(&self, library: Library, key: &str) -> Result<Option<(Fingerprint, Value)>, WriteError> {
        if !valid_key(key) {
            return Err(WriteProblem::ProposalUnreadable.into());
        }
        let response = self.get(&format!("{}/collections/{key}", self.prefix(library)))?;
        if response.status().as_u16() == 404 {
            return Ok(None);
        }
        let found: Value = read_json(response)?;
        let data = &found["data"];
        let called = data["name"].as_str().ok_or(WriteProblem::ZoteroWrite)?;
        if found["key"] != key || !found["version"].is_u64() {
            return Err(WriteProblem::ZoteroWrite.into());
        }
        let trashed = data["deleted"] == true || data["deleted"] == 1;
        Ok((!trashed).then_some((Fingerprint::of_bytes(called.as_bytes()), found)))
    }

    /// A receipt may outlive its reply. Reconcile by proposed key only,
    /// without resending a create or replacing anyone's later edits.
    fn reconcile(
        &self,
        library: Library,
        receipt: &mut CollectionReceipt,
        cancel: &Cancellation,
    ) -> Result<(), WriteError> {
        if !receipt.expected.iter().all(|key| valid_key(key)) {
            return Err(WriteProblem::ProposalUnreadable.into());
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
        // A later version can include somebody else’s move or edit.
        Ok(())
    }

    /// Only a collection that still is what Ibis made goes. One that holds
    /// something more, or was changed, is the person's own by now.
    fn uncollect(
        &self,
        writer: &DirectWriter,
        library: Library,
        id: &Fingerprint,
        made: &Collected,
    ) -> Result<Claim, WriteError> {
        let receipt = &made.receipt;
        let created = receipt.version.ok_or(WriteProblem::Changed)?;
        let is = if let Some((name, found)) = self.standing(library, &receipt.key)? {
            if name != made.name {
                return Err(WriteProblem::Changed.into());
            }
            let path = format!("{}/collections/{}", self.prefix(library), receipt.key);
            let held: HashMap<String, u64> = read_json(self.get(&format!("{path}/items/top?format=versions"))?)?;
            let version = found["version"].as_u64().ok_or(WriteProblem::ZoteroWrite)?;
            if created != version
                || found["data"]["parentCollection"] != false
                || found["meta"]["numCollections"] != 0
                || !held.keys().all(|key| receipt.expected.contains(key))
            {
                return Err(WriteProblem::Changed.into());
            }
            let record = writer.book.record(id).ok_or(WriteProblem::Changed)?;
            writer.book.withdraw(id, &record.change.steps[0], |permit| {
                self.allowed(permit, &made.library, true)?.trash(&path, version)
            })?
        } else if made.pending {
            return Err(WriteProblem::ZoteroWrite.into());
        } else {
            Became::Gone
        };
        writer.book.keep_collection(id, None)?;
        Ok(is.at(&receipt.key))
    }

    fn collection_members(
        &self,
        request: &CollectionRequest<'_>,
        report: &mut CollectionReport,
    ) -> Result<Vec<Membership>, WriteError> {
        let Destination::Zotero { library, zotero, .. } = request.destination else {
            return Err(WriteProblem::LibraryKind.into());
        };
        let scoped = |citation: &Citation<'_>| {
            let (id, _, external) = citation.resolved?;
            [id, external]
                .into_iter()
                .find(|item| &item.library == library)
                .map(|item| item.key.clone())
                .filter(|key| valid_key(key))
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
        let save = |id: &Fingerprint, receipt: &CollectionReceipt, pending: bool| {
            let kept = Collected {
                library: library.clone(),
                target: scope.clone(),
                name: hash.clone(),
                source: source.clone(),
                receipt: receipt.clone(),
                pending,
            };
            writer.book.keep_collection(id, Some(kept))
        };
        let prefix = self.prefix(*zotero);
        if let Some((
            id,
            Collected {
                source: approved,
                mut receipt,
                pending,
                ..
            },
        )) = writer.book.collection(|one| one.target == scope && one.name == hash)?
        {
            let standing = self.standing(*zotero, &receipt.key)?;
            if standing.is_some_and(|(name, _)| name == hash) {
                if confirm.is_some_and(|token| token != &receipt.operation) {
                    return Err(WriteProblem::Changed.into());
                }
                // The document cites something else by now. What it cited stays as it is.
                if approved != source {
                    if confirm.is_some() {
                        return Err(WriteProblem::Changed.into());
                    }
                    self.collection_members(&request, &mut report)?;
                    report.existing = Some(receipt.key);
                    return Ok(report);
                }
                if pending {
                    self.reconcile(*zotero, &mut receipt, cancel)?;
                    save(&id, &receipt, false)?;
                }
                if receipt.version.is_some() {
                    writer.book.received(&receipt.operation, library, &receipt.key)?;
                }
                report.receipt = Some(receipt);
                return Ok(report);
            }
            if pending {
                // A missing collection cannot disprove a delayed create.
                return Err(WriteProblem::ZoteroWrite.into());
            }
            writer.book.keep_collection(&id, None)?;
        }
        let version = self.library_version(*zotero)?;
        let mut updates = self.collection_members(&request, &mut report)?;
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
        let step = logbook::zotero::step(
            library,
            &receipt.key,
            receipt.operation.clone(),
            Some(receipt.operation.as_str()),
            None,
        );
        let mut steps = vec![step];
        for batch in updates.chunks(50) {
            let keys = batch
                .iter()
                .map(|update| update.key.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            steps.push(logbook::zotero::step(
                library,
                &keys,
                receipt.operation.clone(),
                None,
                None,
            ));
        }
        let mut change = logbook::Change::by_person("zotero-collection", name.into(), steps)?;
        change.undo = logbook::Undo::Collection;
        change.answers = Some(receipt.operation.clone());
        let result = writer.book.requests(change, |requests| {
            save(&requests.id, &receipt, true)?;
            let result = requests.next(|permit| {
                let made = client.allowed(permit, library, false)?.create(
                    &path,
                    version,
                    json!({"key":receipt.key,"version":0,"name":name,"parentCollection":false}),
                )?;
                if made.0 != receipt.key {
                    return Err(WriteProblem::ZoteroWrite.into());
                }
                Ok(made)
            });
            match result {
                Ok((key, mut version)) if key == receipt.key => {
                    receipt.version = Some(version);
                    for batch in updates.chunks(50) {
                        save(&requests.id, &receipt, true).map_err(|_| WriteProblem::ZoteroWrite)?;
                        let Ok((body, next)) = requests.next(|permit| {
                            super::cancelled(cancel)?;
                            authorize()?.allowed(permit, library, false)?.post_objects(
                                &format!("{prefix}/items"),
                                version,
                                batch,
                            )
                        }) else {
                            break;
                        };
                        version = next;
                        for (i, item) in batch.iter().enumerate() {
                            if let Some(key) = written_key(&body, i).filter(|key| item.key == *key) {
                                receipt.added.push(key.into());
                            }
                        }
                    }
                    save(&requests.id, &receipt, receipt.added.len() != receipt.expected.len())
                        .map_err(|_| WriteProblem::ZoteroWrite)?;
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        WriteProblem::Changed
                            | WriteProblem::ZoteroReadOnly
                            | WriteProblem::ZoteroAuthorization
                            | WriteProblem::ZoteroKey
                    ) =>
                {
                    return Err(err);
                }
                _ => return Err(WriteProblem::ZoteroWrite.into()),
            }
            Ok(())
        });
        if let Err(error) = result
            && error.kind() != WriteProblem::ZoteroWrite
        {
            return Err(error);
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
    #[cfg(test)]
    if let Some(key) = tests::next_key() {
        return Ok(key);
    }
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|_| WriteProblem::NotSaved)?;
    Ok(bytes
        .into_iter()
        .map(|byte| char::from(ALPHABET[usize::from(byte & 31)]))
        .collect())
}

#[cfg(test)]
pub(crate) fn serve_zotero(answer: impl FnMut(&str, &Value) -> (u16, u64, Value) + 'static) {
    tests::serve(answer);
}

/// Whether the served Zotero lets Ibis write. Answers whether it was asked.
#[cfg(test)]
pub(crate) fn allow_in_zotero(allowed: bool) -> bool {
    tests::allow(allowed)
}

#[cfg(test)]
mod app;

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::service::sources::zotero_fixture::app::assert_known;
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

    fn publish(client: &Client, plan: Plan, receipt: AddedTo) -> Made {
        let temp = tempfile::tempdir().unwrap();
        let book = Logbook::beside(&temp.path().join("settings.json"));
        let mut proposal = crate::write::ReferenceRequest::by_person(
            Destination::Zotero {
                library: LibraryId::digest(b"invented"),
                zotero: plan.library,
                route: client.route.clone(),
                name: "Invented".into(),
            },
            Map::new(),
        );
        proposal.receipt = Some(receipt);
        let made = client
            .add(&book, plan, &proposal, None, &Cancellation::default())
            .unwrap();
        let (_, record) = book.undoable().pop().unwrap();
        assert!(record.states.iter().flatten().all(|s| *s == logbook::State::Done));
        assert!(record.added().is_some());
        made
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
            permit: Some(Permit {
                change: Fingerprint::of_bytes(b"script"),
                proof: Fingerprint::of_bytes(b"script"),
                step: 0,
                document: logbook::Document::Zotero {
                    library: LibraryId::new("invented").unwrap(),
                },
                back: false,
                until: u64::MAX,
            }),
            root: ROOT.into(),
            route,
            key: "a".repeat(32),
            settings: None,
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

    /// A Zotero that answers `(status, version, body)` to whatever it is asked,
    /// also through `connect`, until the test ends.
    pub(in crate::write) fn serve(mut answer: impl FnMut(&str, &Value) -> (u16, u64, Value) + 'static) -> Route {
        SCRIPT.set(Some(Box::new(move |request| {
            let (status, version, body) = answer(&request.line, &request.json());
            Ok(Response::builder()
                .status(status)
                .header(SERVER, "InventedServer")
                .header("Zotero-API-Version", "3")
                .header(LAST_VERSION, version)
                .body(Body::builder().data(body.to_string()))
                .unwrap())
        })));
        SERVED.set(true);
        Route::Local {
            server: "InventedServer".into(),
            profile: LibraryId::new("invented").unwrap(),
        }
    }

    /// Ask the Zotero at `root` from now on. New keys count up, so each run
    /// sends the same.
    pub(super) fn real(root: &str) {
        REAL.set(Some((root.to_owned(), 0)));
        SERVED.set(true);
    }

    /// Requests without a time of their own get two seconds, so a slow test needn't be long.
    pub(super) fn hasty() -> Option<&'static Agent> {
        static HASTY: OnceLock<Agent> = OnceLock::new();
        let start = || {
            let config = Agent::config_builder().timeout_global(Some(Duration::from_secs(2)));
            config.http_status_as_error(false).proxy(None).build().into()
        };
        IN_A_HURRY.get().then(|| HASTY.get_or_init(start))
    }

    pub(super) fn next_key() -> Option<String> {
        REAL.with_borrow_mut(|real| {
            let (_, drawn) = real.as_mut()?;
            *drawn += 1;
            Some(format!("NVENTED{}", char::from(ALPHABET[*drawn])))
        })
    }

    pub(super) fn served(route: &Route) -> Option<Client> {
        SERVED.get().then(|| Client {
            permit: None,
            root: REAL.with_borrow(|real| real.as_ref().map_or(ROOT, |real| &real.0).to_owned()),
            route: route.clone(),
            key: "a".repeat(32),
            settings: None,
        })
    }

    const ROOT: &str = "http://127.0.0.1:23119/api/";
    type Reply = Result<Response<Body>, ureq::Error>;
    type Script = Box<dyn FnMut(&Request) -> Reply>;
    thread_local! {
        static SCRIPT: RefCell<Option<Script>>=const {RefCell::new(None)};
        static REAL: RefCell<Option<(String, usize)>> = const { RefCell::new(None) };
        static REMAINING: std::cell::Cell<usize>=const {std::cell::Cell::new(0)};
        static SERVED: std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
        static ALLOWED: std::cell::Cell<bool>=const {std::cell::Cell::new(true)};
        static IN_A_HURRY: std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
        static ASKED: std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    }

    pub(super) fn allow(allowed: bool) -> bool {
        ALLOWED.set(allowed);
        ASKED.take()
    }

    pub(super) fn allowed() -> bool {
        ALLOWED.get()
    }

    pub(super) fn asked() -> bool {
        ASKED.set(SERVED.get());
        SERVED.get()
    }

    pub(super) fn respond(req: ureq::http::Request<ureq::SendBody>, next: ureq::middleware::MiddlewareNext) -> Reply {
        if REAL.with_borrow(Option::is_some) {
            return next.handle(req);
        }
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
        assert_known(&request.line);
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
                1 => ("items/top?itemKey=ABCD2345&limit=50", json!([])),
                3 => (
                    "items/top?itemKey=ABCD2345&limit=50",
                    json!([{"key":"ABCD2345","version":3,"data":{"collections":[]}}]),
                ),
                _ => (
                    "collections/top?limit=100&start=0",
                    json!([{"key":"EFGH6789","data":{"name":"Bay"}}]),
                ),
            };
            (format!("GET /api/users/0/{path}"), "200 OK", 4, body)
        });
        let writer = DirectWriter::new(&dir.path().join("settings.json"), &client, Library::User);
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
    fn one_doi_on_two_zotero_items_needs_the_person_and_one_names_that_item() {
        let same = |key: &str| json!({"key":key,"version":27,"data":{"extra":"DOI: 10.1234/TIDES"}});
        let near = json!({"key":"MNPQ2345","version":3,"data":{"DOI":"10.1234/tides-2"}});
        for (items, expected) in [
            (json!([near, same("ABCD2345")]), Ok(Some("ABCD2345".to_owned()))),
            (json!([near]), Ok(None)),
            (json!([same("ABCD2345"), same("EFGH6789")]), Err(WriteProblem::Repeated)),
        ] {
            let (client, done) = zotero(1, move |_, _, _| {
                let path = "users/0/items/top?q=10.1234%2Ftides&qmode=everything&limit=100&start=0";
                (format!("GET /api/{path}"), "200 OK", 27, items.clone())
            });
            let fields = json!({"title":"Tides","DOI":"https://doi.org/10.1234/tides"});
            let found = client.lookup(Library::User, fields.as_object().unwrap());
            assert_eq!(found.map_err(|error| error.kind()), expected);
            done();
        }
    }

    #[test]
    fn manuscript_collection_requires_the_reviewed_scope_and_reconciles_lost_replies() {
        for (lost, partial, steps, count) in [(false, false, 18, 2), (false, true, 19, 1), (true, false, 18, 0)] {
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
                        format!("GET {path}/items/top?itemKey=ABCD2345,EFGH6789&limit=50"),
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
                    _ if step == steps - 2 || step == if lost { 14 } else { 15 } => (
                        format!("GET {path}/collections/{collection}"),
                        "200 OK",
                        5,
                        json!({"key":collection,"version":5,"data":{"name":"Bay","parentCollection":if lost {json!("PARENT12")} else {json!(false)}}}),
                    ),
                    _ => {
                        let mut page = previous;
                        if partial {
                            page[1]["data"]["collections"] = json!([collection]);
                        }
                        (
                            format!("GET {path}/items/top?itemKey=ABCD2345,EFGH6789&limit=50"),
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
                let writer = DirectWriter::new(&settings, &client, Library::Group(42));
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
            assert_eq!(recovered.version, receipt.version);
            assert_eq!(recovered.added, receipt.added);
            let store = crate::write::Proposals::beside(&settings);
            let offer = crate::write::undo::offer(&store, token);
            if lost {
                assert!(offer.is_none());
                let writer = DirectWriter::new(&settings, &client, Library::Group(42));
                let (id, made) = writer.book.collection(|_| true).unwrap().unwrap();
                assert_eq!(
                    client
                        .uncollect(&writer, Library::Group(42), &id, &made)
                        .unwrap_err()
                        .kind(),
                    WriteProblem::Changed
                );
            } else {
                assert!(
                    matches!(offer.unwrap().step, crate::write::undo::Step::Collection { title, .. } if title == "Bay")
                );
            }
            let other = run(None, &changed[1..]).unwrap();
            assert!(
                other.receipt.is_none(),
                "a second manuscript must not inherit the first receipt"
            );
            assert_eq!(other.existing.as_ref(), Some(&receipt.key));
            done();
        }
    }

    #[test]
    fn zotero_without_extra_cannot_accept_a_wikidata_item() {
        let (client, done) = zotero(1, |_, _, _| {
            (
                "GET /api/itemTypeFields?itemType=book".into(),
                "200 OK",
                7,
                json!([{"field":"title"}]),
            )
        });
        let fields = json!({"type":"book","title":"Invented atlas","wikidata":"Q999900001"});
        let result = client.prepare(Library::Group(42), 7, fields.as_object().unwrap(), None, true, None);
        assert_eq!(result.err(), Some(WriteError::about("wikidata")));
        done();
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
                    "GET /api/itemTypeFields?itemType=book".into(),
                    "200 OK",
                    7,
                    json!([{"field":"title"},{"field":"extra"}]),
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
                    // What Zotero has no field for keeps its line, each once.
                    let extra = "PMID: 123\njurisdiction: us\nWikidata: Q999900001\nDOI: 10.1234/atlas\nISBN: 9780000000002\noriginal-date: 1887";
                    assert_eq!(payload[0]["extra"], extra);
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
        let fields = json!({
            "type":"book","title":"Invented atlas","author":[{"family":"Vale"}],"DOI":"10.1234/atlas",
            "PMID":"123","ISBN":"9780000000002","jurisdiction":"us","original-date":{"date-parts":[[1887]]},
            "wikidata":"Q999900001",
        });
        let plan = client
            .prepare(library, version, fields.as_object().unwrap(), None, true, None)
            .unwrap();
        // Only the route and receipt go in the review journal. The
        // reusable key belongs to the native store and authenticated client.
        let receipt = plan.receipt(&client, None).unwrap();
        let journal = serde_json::to_string(&(&client.route, &receipt)).unwrap();
        assert!(!journal.contains(&client.key));
        let AddedTo::Zotero {
            key,
            version,
            attachment: None,
            attachment_version: None,
        } = receipt.clone()
        else {
            panic!("Zotero receipt")
        };
        let made = publish(&client, plan, receipt);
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
        upload_and_trash(false);
    }

    /// Zotero took the file, and only its answer got lost.
    #[test]
    fn a_pdf_whose_last_answer_got_lost_is_saved_and_can_be_trashed() {
        upload_and_trash(true);
    }

    fn upload_and_trash(lost: bool) {
        let bytes = b"%PDF-1.4 invented".to_vec();
        let md5: String = {
            use md5::{Digest, Md5};
            Md5::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect()
        };
        let sent = bytes.clone();
        let (mut item_key, mut attachment_key) = (String::new(), String::new());
        let (client, worker) = zotero(14 + usize::from(lost), move |step, request, root| {
            if lost && step == 10 {
                return (
                    format!("GET /api/users/0/items/{attachment_key}"),
                    "200 OK",
                    6,
                    json!({"key":attachment_key, "version":6, "data":{"md5":md5}}),
                );
            }
            let step = if lost && step > 10 { step - 1 } else { step };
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
                    "GET /api/itemTypeFields?itemType=book".into(),
                    "200 OK",
                    3,
                    json!([{"field":"title"}]),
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
                    let at = |name: &str| str::from_utf8(&request.body).unwrap().find(name).unwrap();
                    assert!(
                        at("linkMode") < at("filename"),
                        "the Zotero app refuses the other order"
                    );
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
                        if lost {
                            "500 Internal Server Error"
                        } else {
                            "204 No Content"
                        },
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
            .prepare(library, version, fields.as_object().unwrap(), None, false, Some(pdf))
            .unwrap();
        let receipt = plan.receipt(&client, None).unwrap();
        let AddedTo::Zotero {
            key,
            attachment: Some(attachment),
            ..
        } = receipt.clone()
        else {
            panic!("the receipt names the attachment")
        };
        let made = publish(&client, plan, receipt);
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

    /// Add an item with a large PDF to a stand-in that takes the file in small
    /// parts, and calls `part` after each. Answers what was made, how much of the
    /// file arrived, and whether it was registered.
    fn send_large(settings: &Path, part: impl Fn(usize) + Send + 'static) -> (Made, usize, bool) {
        use std::io::{BufRead, BufReader, Write};
        const SIZE: usize = 24 * 1024 * 1024;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let root = format!("http://{address}/api/");
        let to = format!("{root}local/uploads/UPLOAD1");
        let stand_in = std::thread::spawn(move || {
            let (mut version, mut arrived, mut registered) = (3, 0, false);
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                loop {
                    let mut head = Vec::new();
                    let mut line = String::new();
                    while stream.read_line(&mut line).is_ok_and(|read| read > 2) {
                        head.push(std::mem::take(&mut line).to_lowercase());
                    }
                    let Some(first) = head.first().cloned() else { break };
                    if first.starts_with("get /end") {
                        return (arrived, registered);
                    }
                    let size = head.iter().find_map(|line| line.strip_prefix("content-length:"));
                    let size: usize = size.unwrap().trim().parse().unwrap();
                    let (status, body) = if first.contains("/uploads/") {
                        let mut some = vec![0; 1024 * 1024];
                        while arrived < size {
                            match stream.read(&mut some) {
                                Ok(read) if read > 0 => arrived += read,
                                _ => break,
                            }
                            part(arrived);
                        }
                        if arrived < size {
                            break;
                        }
                        ("201 Created", Value::Null)
                    } else {
                        let mut body = vec![0; size];
                        stream.read_exact(&mut body).unwrap();
                        version += 1;
                        if !first.contains("/file") {
                            let sent: Value = serde_json::from_slice(&body).unwrap();
                            ("200 OK", json!({"successful":{"0":{"key":sent[0]["key"]}}}))
                        } else if body.starts_with(b"upload=") {
                            registered = true;
                            ("204 No Content", Value::Null)
                        } else {
                            ("200 OK", json!({"url":to, "uploadKey":"UPLOAD1"}))
                        }
                    };
                    let body = if status.starts_with("204") {
                        String::new()
                    } else {
                        body.to_string()
                    };
                    let length = body.len();
                    let answer = format!(
                        "HTTP/1.1 {status}\r\n{SERVER}: InventedServer\r\n{LAST_VERSION}: {version}\r\nContent-Length: {length}\r\n\r\n{body}"
                    );
                    stream.get_mut().write_all(answer.as_bytes()).unwrap();
                    if registered {
                        return (arrived, registered);
                    }
                }
            }
            unreachable!()
        });
        real(&root);
        IN_A_HURRY.set(true);
        let route = Route::Local {
            server: "InventedServer".into(),
            profile: LibraryId::new("invented").unwrap(),
        };
        let client = Client {
            permit: None,
            root,
            route: route.clone(),
            key: "a".repeat(32),
            settings: Some(settings.to_owned()),
        };
        let plan = Plan {
            library: Library::User,
            version: 3,
            route: route.clone(),
            item: json!({"itemType":"book"}),
            collection: None,
            marked: false,
            pdf: Some(Pdf {
                title: "invented.pdf".into(),
                bytes: vec![b'x'; SIZE],
            }),
        };
        let mut proposal = crate::write::ReferenceRequest::by_person(
            Destination::Zotero {
                library: LibraryId::digest(b"invented"),
                zotero: Library::User,
                route,
                name: "Invented".into(),
            },
            Map::new(),
        );
        proposal.receipt = Some(AddedTo::Zotero {
            key: "ABCD2345".into(),
            version: 4,
            attachment: Some("EFGH2345".into()),
            attachment_version: None,
        });
        let made = client
            .add(
                &Logbook::beside(settings),
                plan,
                &proposal,
                None,
                &Cancellation::default(),
            )
            .unwrap();
        if let Ok(mut end) = std::net::TcpStream::connect(address) {
            let _ = end.write_all(b"GET /end HTTP/1.1\r\n\r\n");
        }
        let (arrived, registered) = stand_in.join().unwrap();
        assert!(registered || arrived < SIZE);
        (made, arrived, registered)
    }

    fn online_actions(settings: &Path, on: bool) {
        std::fs::write(settings, json!({"online_actions":on}).to_string()).unwrap();
    }

    #[test]
    fn a_pdf_gets_the_time_its_size_needs() {
        let temp = tempfile::tempdir().unwrap();
        let settings = temp.path().join("settings.json");
        online_actions(&settings, true);
        let start = std::time::Instant::now();
        // Longer than an ordinary request may take.
        let (made, _, registered) = send_large(&settings, move |_| {
            if start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        assert!(registered && made.pdf_saved);
        assert_eq!((made.version, made.attachment_version), (4, Some(7)));
    }

    #[test]
    fn online_actions_off_stops_a_pdf_on_its_way() {
        let temp = tempfile::tempdir().unwrap();
        let settings = temp.path().join("settings.json");
        online_actions(&settings, true);
        let off = settings.clone();
        let (made, _, registered) = send_large(&settings, move |arrived| {
            if arrived > 0 {
                online_actions(&off, false);
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        assert!(!registered && !made.pdf_saved);
        // The reference stays, and Undo knows the empty attachment with it.
        assert_eq!((made.version, made.attachment_version), (4, Some(5)));
    }

    #[test]
    fn a_missing_or_different_item_cannot_settle_a_lost_create_reply() {
        use crate::write::{Destination, Proposals, ReferenceRequest, ReviewState};
        use ibis_core::contract::write::{WriteLookup, WriteStatus};
        let temp = tempfile::tempdir().unwrap();
        let settings = temp.path().join("settings.json");
        let store = Proposals::beside(&settings);
        let deliveries = crate::logbook::Logbook::beside(&settings);
        let lock = store.lock().unwrap();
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
        let mut proposal = ReferenceRequest::by_person(
            target,
            json!({"type":"book","title":"A map"}).as_object().unwrap().clone(),
        );
        proposal.status = ReviewState::Writing;
        proposal.receipt = Some(AddedTo::Zotero {
            key: "ABCD2345".into(),
            version: 7,
            attachment: None,
            attachment_version: None,
        });
        let proposal = store.create(proposal, vec![]).unwrap();
        let step = logbook::zotero::step(
            proposal.target.library(),
            "ABCD2345",
            Fingerprint::of_bytes(b"map"),
            Some(&logbook::zotero::addition(&proposal).unwrap()),
            None,
        );
        let mut change = logbook::Change::by_person("add-reference", "A map".into(), vec![step]).unwrap();
        proposal.answer(&mut change);
        change.undo = logbook::Undo::Item { step: 0 };
        deliveries
            .send_each(change, |_| Err(WriteProblem::ZoteroWrite.into()))
            .unwrap_err();
        let lookup = WriteLookup {
            operation: proposal.id.clone(),
        };
        deliveries.record_outcome(proposal.outcome().unwrap(), true).unwrap();
        for status in [ReviewState::Writing, ReviewState::Writing, ReviewState::Kept] {
            let recovered = lock.recover(store.list().unwrap(), &settings, &client.root).unwrap();
            assert_eq!(recovered[0].status, status);
            assert_eq!(deliveries.lookup(&lookup).unwrap(), recovered[0].outcome());
        }
        assert_eq!(
            deliveries.lookup(&lookup).unwrap().unwrap().status,
            WriteStatus::Committed
        );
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
    fn a_zotero_that_never_answers_is_not_called_closed() {
        use ibis_core::contract::{EngineError, ErrorReason, Problem};
        let reason = |route, error: &ureq::Error| {
            let client = Client {
                permit: None,
                root: String::new(),
                route,
                key: String::new(),
                settings: None,
            };
            let error = client.unanswered(error);
            // It may have come through all the same, so it stays as doubtful as any lost answer.
            assert_eq!(error.kind(), WriteProblem::ZoteroWrite);
            ibis_core::contract::EngineError::from(error).reason
        };
        let local = || Route::Local {
            server: "invented".into(),
            profile: LibraryId::digest(b"invented"),
        };
        let late = ureq::Error::Timeout(ureq::Timeout::Global);
        assert_eq!(reason(local(), &late), Some(ErrorReason::ZoteroSilent));
        // The sentence shown says so too.
        let shown = "reason-zotero-silent";
        assert_eq!(Problem::from(WriteError::silent()).info.message.id, shown);
        assert_eq!(
            EngineError::from(WriteError::silent()).recovery_info().message.id,
            shown
        );
        assert_eq!(
            reason(local(), &ureq::Error::ConnectionFailed),
            Some(ErrorReason::OnlineZotero)
        );
        assert_eq!(
            reason(Route::Web { account: 1 }, &late),
            Some(ErrorReason::OnlineZotero)
        );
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
