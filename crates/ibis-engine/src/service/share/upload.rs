//! One-shot upload of a reviewed pack. Keep the renderer's text and stamped
//! attachment handles, never a shell-supplied path or credential.
use super::{Content, READING_LIST, write_content, written};
use crate::home::Words;
use crate::online::{gist, zenodo};
use crate::service::accounts::{self, ServiceAccount};
use crate::{Cancellation, Engine};
use ibis_core::contract::home::HomeUploadOffer;
use ibis_core::contract::settings::SettingsEntryPurpose;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint};
use ibis_os::secrets::Account;

#[derive(Default)]
pub(crate) struct UploadPlan {
    pub(super) files: Vec<(String, Content)>,
    offers: Vec<(String, ServiceAccount, Fingerprint)>,
}

pub(crate) struct UploadResult {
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
        let mut rows = Vec::new();
        for account in accounts::UPLOADS {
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
            let key = if online { read(account.store) } else { Ok(None) };
            let names: Vec<_> = self.selected(gist).map(|(name, _)| name).collect();
            row.review = match key {
                _ if !online => words.get("reason-online-actions-off"),
                Err(error) => words.get(accounts::status(Err(error))),
                Ok(None) => words.get("home-upload-setup"),
                Ok(Some(token)) if !accounts::valid_token(token.trim()) => words.get("reason-upload-sign-in"),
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
                Ok(Some(token)) => {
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
        Ok(rows)
    }

    pub(crate) fn send(
        self,
        engine: &Engine,
        confirmation: &str,
        words: Words,
        cancel: &Cancellation,
        read: impl FnOnce(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<UploadResult, EngineError> {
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
        Ok(UploadResult {
            message: words.with(message, &[("files", &files.len().to_string())]),
            link,
            files,
        })
    }
}
