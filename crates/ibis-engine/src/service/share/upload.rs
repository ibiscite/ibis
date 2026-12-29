//! One-shot upload of a reviewed pack. Keep the renderer's text and stamped
//! attachment handles, never a shell-supplied path or credential.
use super::{Content, PackFile, PackReview, READING_LIST, health, sizes, write_content, written};
use crate::home::Words;
use crate::online::{gist, zenodo};
use crate::request::{UploadRequest, UploadTo};
use crate::service::accounts::{self, ServiceAccount};
use crate::{Cancellation, Engine};
use ibis_core::contract::home::HomeUploadOffer;
use ibis_core::contract::settings::SettingsEntryPurpose;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, FingerprintWriter};
use ibis_os::secrets::Account;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::io::{Seek, Write};

/// The one line shown when no account can receive the pack.
fn blocked(words: Words, why: &str) -> HomeUploadOffer {
    HomeUploadOffer {
        destination: words.get("account-uploads"),
        label: String::new(),
        review: words.get(why),
        confirmation: None,
    }
}

/// A file as it goes out, with the name it has on this computer when that
/// differs: only that one tells a person which file it is.
fn listed(words: Words, name: &str, content: &Content) -> String {
    let Content::Pdf(pdf) = content else {
        return name.to_owned();
    };
    let own: String = pdf
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_control() || ibis_core::model::is_hidden(c) {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect();
    if own == name {
        own
    } else {
        words.with("home-review-file", &[("name", name), ("original", &own)])
    }
}

/// Reads a file once: writes it to `out` and says what it held.
fn held<W: Write>(content: &Content, out: W, cancel: &Cancellation) -> Result<(Fingerprint, W), EngineError> {
    let mut out = FingerprintWriter::new(out);
    write_content(content, &mut out, cancel)?;
    Ok(out.finish())
}

#[derive(Default)]
pub(crate) struct UploadPlan {
    pub(super) files: Vec<(String, Content)>,
    /// Links in the pack that can open a page that isn't public.
    pub(super) links: Vec<String>,
    offers: Vec<(String, ServiceAccount, Fingerprint)>,
    /// What every file held when it was shown, in the order of `files`.
    prints: Vec<Fingerprint>,
}

/// What an upload would send. Reading this sends nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UploadResult {
    /// Who would receive which files, or why nothing can be sent.
    pub message: String,
    /// An account is ready to receive them. Only a person can then say yes, in the app or at a terminal.
    pub ready: bool,
    pub files: Vec<PackFile>,
}

/// How an upload ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadState {
    Complete,
    /// Something was made online, and not every file is known to be there.
    Partial,
    /// The service gave no answer Ibis can rely on.
    Unknown,
}

/// What an upload did.
#[derive(Debug)]
pub struct Uploaded {
    pub state: UploadState,
    pub message: String,
    /// The draft or Gist, or without one the page that lists them.
    pub link: String,
    pub(crate) files: Vec<String>,
}

/// A pack prepared for one account and shown to a person. Their yes is
/// [`UploadReview::send`], which uses it up.
pub struct UploadReview {
    pub preview: UploadResult,
    pub source_health: health::SourceHealth,
    held: Option<(UploadPlan, String)>,
}

impl UploadReview {
    /// Send exactly the previewed files to the previewed account, once.
    pub fn send(self, engine: &Engine, cancel: &Cancellation) -> Result<Uploaded, EngineError> {
        self.send_with(engine, cancel, accounts::read)
    }

    pub(crate) fn send_with(
        self,
        engine: &Engine,
        cancel: &Cancellation,
        read: impl FnOnce(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<Uploaded, EngineError> {
        let (plan, confirmation) = self.held.ok_or(ErrorCode::BadInput)?;
        let words = Words(ibis_core::contract::Language::default());
        plan.send(engine, &confirmation, words, cancel, read)
    }
}

impl UploadPlan {
    fn selected(&self, gist: bool) -> impl Iterator<Item = (&str, &Content)> {
        self.files.iter().filter_map(move |(path, content)| {
            if gist && !matches!(content, Content::Bytes(_)) {
                return None;
            }
            Some((path.rsplit('/').next()?, content))
        })
    }

    pub(crate) fn review(
        &mut self,
        online: bool,
        words: Words,
        cancel: &Cancellation,
        read: impl Fn(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<Vec<HomeUploadOffer>, EngineError> {
        self.offers.clear();
        self.prints.clear();
        if !online {
            return Ok(vec![blocked(words, "reason-online-actions-off")]);
        }
        let mut rows: Vec<HomeUploadOffer> = Vec::new();
        // An account nobody added is not an offer, only the way to add one is.
        for account in accounts::UPLOADS {
            let Some(key) = read(account.store).transpose() else {
                continue;
            };
            let gist = account.purpose == SettingsEntryPurpose::GistToken;
            let destination = words.get(account.label);
            let label = words.with(
                if gist { "home-upload-gist" } else { "home-upload-draft" },
                &[("account", &destination)],
            );
            let mut row = HomeUploadOffer {
                destination,
                label,
                review: String::new(),
                confirmation: None,
            };
            let names: Vec<_> = self.selected(gist).map(|(name, _)| name).collect();
            row.review = match key {
                Err(error) => words.get(accounts::status(Err(error))),
                Ok(token) if !accounts::valid_token(token.trim()) => words.get("reason-upload-sign-in"),
                _ if names.is_empty()
                    || (!gist && names.len() > zenodo::MAX_FILES)
                    || (gist
                        && self
                            .selected(true)
                            .any(|(_, c)| matches!(c, Content::Bytes(b) if b.len() > gist::MAX_FILE_BYTES)))
                    || names
                        .iter()
                        .enumerate()
                        .any(|(i, n)| names[..i].iter().any(|other| other.eq_ignore_ascii_case(n))) =>
                {
                    words.get("home-upload-limit")
                }
                Ok(token) => {
                    if self.prints.is_empty() {
                        self.prints = self
                            .files
                            .iter()
                            .map(|(_, content)| held(content, std::io::sink(), cancel).map(|(print, _)| print))
                            .collect::<Result<_, _>>()?;
                    }
                    let mut bytes = [0u8; 16];
                    getrandom::fill(&mut bytes).map_err(|_| ErrorCode::Internal)?;
                    let confirmation = Fingerprint::of_bytes(&bytes).as_str().to_owned();
                    let who = words.with(
                        "account-identity",
                        &[("name", &row.destination), ("id", &accounts::key_id(&token))],
                    );
                    let audience = words.with(
                        if gist { "home-review-gist" } else { "home-review-draft" },
                        &[("account", &who)],
                    );
                    let mut review = format!("{}\n{audience}", super::pack_word("app-share-page-title"));
                    for (name, content) in self.selected(gist) {
                        review.push('\n');
                        review.push_str(&listed(words, name, content));
                    }
                    if !self.links.is_empty() {
                        review.push('\n');
                        review.push_str(&words.get("home-review-links"));
                        for link in &self.links {
                            review.push('\n');
                            review.push_str(link);
                        }
                    }
                    self.offers
                        .push((confirmation.clone(), account, Fingerprint::of_bytes(token.as_bytes())));
                    row.confirmation = Some(confirmation);
                    review
                }
            };
            rows.push(row);
        }
        if let [first, rest @ ..] = rows.as_slice() {
            // A password store that is locked is locked for every account.
            if first.confirmation.is_none() && rest.iter().all(|offer| offer.review == first.review) {
                let review = first.review.clone();
                rows = vec![HomeUploadOffer {
                    review,
                    ..blocked(words, "home-upload-setup")
                }];
            }
        } else {
            rows.push(blocked(words, "home-upload-setup"));
        }
        Ok(rows)
    }

    pub(crate) fn send(
        self,
        engine: &Engine,
        confirmation: &str,
        words: Words,
        cancel: &Cancellation,
        read: impl FnOnce(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<Uploaded, EngineError> {
        let changed = || EngineError::new(ErrorCode::BadInput);
        let (_, account, expected) = self
            .offers
            .iter()
            .find(|(id, _, _)| id == confirmation)
            .ok_or_else(changed)?;
        engine.check_online_actions(cancel)?;
        let token = read(account.store)?
            .filter(|key| Fingerprint::of_bytes(key.as_bytes()) == *expected)
            .ok_or_else(changed)?;
        let title = super::pack_word("app-share-page-title");
        let gist = account.purpose == SettingsEntryPurpose::GistToken;
        let mut files = Vec::new();
        let result = if gist {
            let mut texts = Vec::new();
            for (name, content) in self.selected(true) {
                let Content::Bytes(bytes) = content else {
                    return Err(changed());
                };
                let text = std::str::from_utf8(bytes).map_err(|_| changed())?;
                texts.push((name.to_owned(), text.to_owned()));
                files.push(name.to_owned());
            }
            gist::create(&engine.online_http(cancel)?, token.trim(), &title, &texts, cancel)
                .map(|link| (UploadState::Complete, "home-uploaded-gist", link))
        } else {
            // Compare every file with what was shown before creating anything
            // remotely. What is sent is the copy that was compared, in a file no
            // name leads to.
            let mut copies = Vec::new();
            let mut description = String::new();
            for ((name, content), shown) in self.selected(false).zip(&self.prints) {
                cancel.check()?;
                if name == READING_LIST
                    && let Content::Bytes(bytes) = content
                {
                    let list = std::str::from_utf8(bytes).map_err(|_| changed())?;
                    if let Some((_, body)) = list.split_once("<ol>")
                        && let Some((items, _)) = body.split_once("</ol>")
                    {
                        description = format!("<ol>{items}</ol>");
                    }
                }
                let copy = tempfile::tempfile().map_err(|e| written(&e))?;
                let (print, mut copy) = held(content, copy, cancel)?;
                if print != *shown {
                    return Err(changed());
                }
                copy.rewind().map_err(|e| written(&e))?;
                copies.push((name.to_owned(), copy));
                files.push(name.to_owned());
            }
            let sandbox = account.purpose == SettingsEntryPurpose::ZenodoSandboxToken;
            zenodo::draft(engine, token.trim(), sandbox, &title, &description, copies, cancel).map(|draft| {
                if draft.complete {
                    (UploadState::Complete, "home-uploaded-zenodo", draft.link)
                } else {
                    (UploadState::Partial, "home-upload-partial", draft.link)
                }
            })
        };
        let (state, message, link) = match result {
            Ok(receipt) => receipt,
            Err(error)
                if error.reason == Some(ErrorReason::UploadSignIn)
                    || error.reason == Some(ErrorReason::OnlineActionsOff)
                    || error.reason == Some(ErrorReason::OnlineLimited)
                    || error.code == ErrorCode::ResourceLimit =>
            {
                return Err(error);
            }
            // A lost POST response is not evidence that the service did nothing.
            Err(_) => (UploadState::Unknown, "home-upload-unknown", account.dashboard.into()),
        };
        Ok(Uploaded {
            state,
            message: words.with(message, &[("files", &files.len().to_string())]),
            link,
            files,
        })
    }
}

impl Engine {
    /// Say who would receive which files of a pack. Nothing leaves this computer.
    pub(crate) fn upload(
        &self,
        request: &UploadRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<UploadResult>, EngineError> {
        let review = self.review_upload(request, cancel)?;
        Ok(health::Checked {
            value: review.preview,
            source_health: review.source_health,
        })
    }

    /// Prepare a pack for a person to look at. No request a program can send reaches the yes.
    pub fn review_upload(&self, request: &UploadRequest, cancel: &Cancellation) -> Result<UploadReview, EngineError> {
        self.review_upload_with(request, cancel, accounts::read)
    }

    pub(crate) fn review_upload_with(
        &self,
        request: &UploadRequest,
        cancel: &Cancellation,
        read: impl Fn(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<UploadReview, EngineError> {
        if request.pack.destination.is_some() {
            return Err(ErrorCode::BadInput.into());
        }
        let purpose = match request.to {
            UploadTo::Zenodo => SettingsEntryPurpose::ZenodoToken,
            UploadTo::ZenodoSandbox => SettingsEntryPurpose::ZenodoSandboxToken,
            UploadTo::Gist => SettingsEntryPurpose::GistToken,
        };
        let words = Words(ibis_core::contract::Language::default());
        let mut review = PackReview::default();
        let source_health = self
            .share_with_review(&request.pack, cancel, Some(&mut review))?
            .source_health;
        let mut plan = review.upload;
        let only = |account: Account| {
            let named = accounts::UPLOADS
                .iter()
                .any(|a| a.purpose == purpose && a.store == account);
            if named { read(account) } else { Ok(None) }
        };
        let offer = plan
            .review(self.online_actions_enabled(), words, cancel, only)?
            .pop()
            .ok_or(ErrorCode::Internal)?;
        // The reading lists are written again for an upload, so their sizes are taken here.
        let mut files = sizes(&plan.files);
        if request.to == UploadTo::Gist {
            files.retain(|file| {
                plan.selected(true)
                    .any(|(name, _)| file.path.rsplit('/').next() == Some(name))
            });
        }
        Ok(UploadReview {
            preview: UploadResult {
                message: offer.review,
                ready: offer.confirmation.is_some(),
                files,
            },
            source_health,
            held: offer.confirmation.map(|confirmation| (plan, confirmation)),
        })
    }
}
