//! One-shot upload of a reviewed pack. Keep the renderer's text and stamped
//! attachment handles, never a shell-supplied path or credential.
use super::{Content, PackFile, PackReview, READING_LIST, health, write_content, written};
use crate::home::Words;
use crate::online::{gist, zenodo};
use crate::request::{UploadRequest, UploadTo};
use crate::service::accounts::{self, ServiceAccount};
use crate::{Cancellation, Engine};
use ibis_core::contract::home::HomeUploadOffer;
use ibis_core::contract::settings::SettingsEntryPurpose;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint};
use ibis_os::secrets::Account;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The one line shown when no account can receive the pack.
fn blocked(words: Words, why: &str) -> HomeUploadOffer {
    HomeUploadOffer {
        destination: words.get("account-uploads"),
        label: String::new(),
        review: words.get(why),
        confirmation: None,
    }
}

#[derive(Default)]
pub(crate) struct UploadPlan {
    pub(super) files: Vec<(String, Content)>,
    offers: Vec<(String, ServiceAccount, Fingerprint)>,
}

/// What an upload would send, or what it sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UploadResult {
    /// Who receives which files, or why nothing can be sent.
    pub message: String,
    /// Send this to upload exactly what the message shows. Absent when nothing can be sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<Fingerprint>,
    /// The draft or Gist. Present once the pack was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    pub files: Vec<PackFile>,
}

pub(crate) struct Sent {
    pub message: String,
    pub link: String,
    pub files: Vec<String>,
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
        read: impl Fn(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<Vec<HomeUploadOffer>, EngineError> {
        self.offers.clear();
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
                    let review = format!(
                        "{}\n{audience}\n{}",
                        super::pack_word("app-share-page-title"),
                        names.join("\n")
                    );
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
    ) -> Result<Sent, EngineError> {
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
                .map(|link| ("home-uploaded-gist", link))
        } else {
            // Revalidate all attachments before creating anything remotely.
            let stage = tempfile::tempdir().map_err(|e| written(&e))?;
            let mut paths = Vec::new();
            let mut description = String::new();
            for (name, content) in self.selected(false) {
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
                let path = stage.path().join(paths.len().to_string());
                let mut file = std::fs::File::create_new(&path).map_err(|e| written(&e))?;
                write_content(content, &mut file, cancel)?;
                paths.push((name.to_owned(), path));
                files.push(name.to_owned());
            }
            let sandbox = account.purpose == SettingsEntryPurpose::ZenodoSandboxToken;
            zenodo::draft(engine, token.trim(), sandbox, &title, &description, &paths, cancel).map(|draft| {
                (
                    if draft.complete {
                        "home-uploaded-zenodo"
                    } else {
                        "home-upload-partial"
                    },
                    draft.link,
                )
            })
        };
        let (message, link) = match result {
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
            Err(_) => ("home-upload-unknown", account.dashboard.into()),
        };
        Ok(Sent {
            message: words.with(message, &[("files", &files.len().to_string())]),
            link,
            files,
        })
    }
}

/// Hashes what an upload reads, so a yes covers those very bytes.
struct Hashed(Sha256);

impl std::io::Write for Hashed {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl UploadPlan {
    /// The account and every byte of the files it would receive.
    fn fingerprint(
        &self,
        purpose: SettingsEntryPurpose,
        cancel: &Cancellation,
    ) -> Result<Option<Fingerprint>, EngineError> {
        let Some((_, account, token)) = self.offers.iter().find(|(_, account, _)| account.purpose == purpose) else {
            return Ok(None);
        };
        let mut hashed = Hashed(Sha256::new());
        let mut whole = format!("{}\n{}", account.store.name, token.as_str());
        for (name, content) in self.selected(purpose == SettingsEntryPurpose::GistToken) {
            write_content(content, &mut hashed, cancel)?;
            let bytes = hashed.0.finalize_reset();
            whole.push_str(&format!("\n{name}\n{}", Fingerprint::of_bytes(&bytes).as_str()));
        }
        Ok(Some(Fingerprint::of_bytes(whole.as_bytes())))
    }
}

impl Engine {
    /// Say who would receive which files of a pack, or send the pack a `confirm` was given for.
    pub(crate) fn upload(
        &self,
        request: &UploadRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<UploadResult>, EngineError> {
        self.upload_with(request, cancel, accounts::read)
    }

    pub(crate) fn upload_with(
        &self,
        request: &UploadRequest,
        cancel: &Cancellation,
        read: impl Fn(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<health::Checked<UploadResult>, EngineError> {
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
        let health::Checked { value, source_health } =
            self.share_with_review(&request.pack, cancel, Some(&mut review))?;
        let mut plan = review.upload;
        let only = |account: Account| {
            let named = accounts::UPLOADS
                .iter()
                .any(|a| a.purpose == purpose && a.store == account);
            if named { read(account) } else { Ok(None) }
        };
        let offer = plan
            .review(self.online_actions_enabled(), words, only)?
            .pop()
            .ok_or(ErrorCode::Internal)?;
        let checked = |value| Ok(health::Checked { value, source_health });
        let mut files: Vec<PackFile> = value.files;
        if request.to == UploadTo::Gist {
            files.retain(|file| {
                plan.selected(true)
                    .any(|(name, _)| file.path.rsplit('/').next() == Some(name))
            });
        }
        let confirm = plan.fingerprint(purpose, cancel)?;
        let (Some(confirmation), Some(_)) = (
            &offer.confirmation,
            request.confirm.as_ref().filter(|c| confirm.as_ref() == Some(c)),
        ) else {
            return checked(UploadResult {
                message: offer.review,
                confirm,
                link: None,
                files,
            });
        };
        let sent = plan.send(self, confirmation, words, cancel, only)?;
        checked(UploadResult {
            message: sent.message,
            confirm: None,
            link: Some(sent.link),
            files,
        })
    }
}
