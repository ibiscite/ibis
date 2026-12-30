//! Sending a prepared pack to a service. What goes out is shown first, and one yes covers
//! those files, that account and one try. An ability only declares its services; it never
//! asks, reads a token or decides what is sent. Keep the renderer's text and stamped
//! attachment handles, never a shell-supplied path or credential.
use crate::health;
use crate::home::Words;
use crate::logbook::{Change, Document, Edit, Permit, State, Step, Text};
use crate::request::AbilityRequest;
use crate::service::accounts::{self, ServiceAccount};
use crate::service::share::{Content, PackReview, TEXT_LIST, pack_word, sizes, write_content, written};
use crate::{Cancellation, Engine};
use ibis_core::contract::ability::{PackFile, ShownSend};
use ibis_core::contract::home::HomeSendOffer;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, FingerprintWriter};
use ibis_os::secrets::Account;
use std::fs::File;
use std::io::{Seek, Write};

/// Where an ability can send a pack.
pub struct Sends {
    /// What it is called while no account is ready, and what to do about that.
    pub title: &'static str,
    pub setup: &'static str,
    /// What to say when a service gave no answer.
    pub unknown: &'static str,
    pub to: &'static [Service],
}

/// The names and the very bytes that were shown.
pub(crate) type Files = Vec<(String, File)>;

/// One service, and the account it is sent to.
pub struct Service {
    pub(crate) account: ServiceAccount,
    /// The button.
    pub label: &'static str,
    /// Who will receive what, before the list of files.
    pub audience: &'static str,
    /// Attached files go too. Otherwise only the pack's own texts do.
    pub attachments: bool,
    pub most_files: usize,
    pub most_text: usize,
    pub(crate) send: fn(&Sending, Files) -> Result<Sent, EngineError>,
}

/// What the person agreed to, except its files.
pub(crate) struct Sending<'a> {
    pub engine: &'a Engine,
    pub permit: &'a Permit,
    pub token: &'a str,
    pub title: &'a str,
    pub cancel: &'a Cancellation,
}

/// What the service made.
pub(crate) struct Sent {
    /// It is all there, and only for those it was meant for.
    pub complete: bool,
    /// The files the service didn't confirm by name and size.
    pub unconfirmed: Vec<String>,
    pub message: &'static str,
    pub link: String,
}

/// The one line shown when no account can receive the pack.
fn blocked(sends: &Sends, words: Words, why: &str) -> HomeSendOffer {
    HomeSendOffer {
        destination: words.get(sends.title),
        label: String::new(),
        review: words.get(why),
        confirmation: None,
        unknown: words.get(sends.unknown),
    }
}

/// No character hides in what a person says yes to.
fn shown(c: char) -> char {
    if c.is_control() || ibis_core::model::is_hidden(c) {
        '\u{fffd}'
    } else {
        c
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
        .map(shown)
        .collect();
    if own == name {
        own
    } else {
        words.with("send-file", &[("name", name), ("original", &own)])
    }
}

/// A temporary file that is gone when it is closed. Where a system can't make
/// one without a name, tempfile ignores it when the name stays behind.
fn nameless() -> std::io::Result<std::fs::File> {
    let file = tempfile::tempfile()?;
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&file.metadata()?) != 0 {
        return Err(std::io::Error::other("a temporary file kept its name"));
    }
    Ok(file)
}

/// Reads a file once: writes it to `out` and says what it held.
fn held<W: Write>(content: &Content, out: W, cancel: &Cancellation) -> Result<(Fingerprint, W), EngineError> {
    let mut out = FingerprintWriter::new(out);
    write_content(content, &mut out, cancel)?;
    Ok(out.finish())
}

#[derive(Default)]
pub(crate) struct SendPlan {
    pub(crate) files: Vec<(String, Content)>,
    /// Links in the pack that can open a page that isn't public.
    pub(crate) links: Vec<String>,
    /// What notes add to the reference files, where nobody would look for them.
    pub(crate) noted: Vec<String>,
    offers: Vec<Offer>,
    /// What every file held when it was shown, in the order of `files`.
    prints: Vec<Fingerprint>,
}

struct Offer {
    confirmation: String,
    service: &'static Service,
    unknown: &'static str,
    token: Fingerprint,
}

/// How it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendState {
    Complete,
    /// Something was made online, and not every file is known to be there.
    Partial,
    /// The service gave no answer Ibis can rely on.
    Unknown,
}

/// What sending did.
#[derive(Debug)]
pub struct SendDone {
    pub state: SendState,
    pub message: String,
    /// What was made, or without it the page that lists the account's own.
    pub link: String,
    /// Those the service confirmed.
    pub(crate) files: Vec<String>,
}

/// A pack prepared for one account and shown to a person. Their yes is
/// [`SendReview::send`], which uses it up.
pub struct SendReview {
    pub preview: ShownSend,
    pub source_health: health::SourceHealth,
    held: Option<(SendPlan, String)>,
}

impl Sends {
    /// The names of the accounts a pack can go to.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.to.iter().map(|service| service.account.name)
    }
}

impl SendReview {
    /// Send exactly the previewed files to the previewed account, once.
    pub fn send(self, engine: &Engine, cancel: &Cancellation) -> Result<SendDone, EngineError> {
        self.send_with(engine, cancel, accounts::read)
    }

    pub(crate) fn send_with(
        self,
        engine: &Engine,
        cancel: &Cancellation,
        read: impl FnOnce(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<SendDone, EngineError> {
        let (plan, confirmation) = self.held.ok_or(ErrorCode::BadInput)?;
        let words = Words(ibis_core::contract::Language::default());
        plan.send(engine, &confirmation, words, cancel, read)
    }
}

impl SendPlan {
    /// The files this service receives, each with its place in the pack.
    fn selected(&self, service: &'static Service) -> impl Iterator<Item = (usize, &str, &Content)> {
        self.files.iter().enumerate().filter_map(|(at, (path, content))| {
            if !service.attachments && !matches!(content, Content::Bytes(_)) {
                return None;
            }
            Some((at, path.rsplit('/').next()?, content))
        })
    }

    /// The reading list as a person reads it. It holds what the other lists do.
    fn list(&self) -> Option<&str> {
        self.files.iter().find_map(|(path, content)| match content {
            Content::Bytes(bytes) if path == TEXT_LIST => std::str::from_utf8(bytes).ok(),
            _ => None,
        })
    }

    pub(crate) fn files_for(&self, service: &'static Service) -> Vec<PackFile> {
        let files: Vec<_> = self.selected(service).collect();
        let sizes = sizes(files.iter().map(|(at, ..)| &self.files[*at]));
        // Under the name the service gets, which has no folder.
        let named = files.iter().zip(sizes);
        named
            .map(|((_, name, _), file)| PackFile {
                path: (*name).to_owned(),
                ..file
            })
            .collect()
    }

    pub(crate) fn review(
        &mut self,
        all: &[&'static Sends],
        online: bool,
        words: Words,
        cancel: &Cancellation,
        read: impl Fn(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<Vec<HomeSendOffer>, EngineError> {
        self.offers.clear();
        self.prints.clear();
        let mut offers = Vec::new();
        for sends in all {
            if online {
                offers.extend(self.offers_of(sends, words, cancel, &read)?);
            } else {
                offers.push(blocked(sends, words, "reason-online-actions-off"));
            }
        }
        Ok(offers)
    }

    fn offers_of(
        &mut self,
        sends: &'static Sends,
        words: Words,
        cancel: &Cancellation,
        read: impl Fn(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<Vec<HomeSendOffer>, EngineError> {
        let mut rows: Vec<HomeSendOffer> = Vec::new();
        // An account nobody added is not an offer, only the way to add one is.
        for service in sends.to {
            let account = service.account;
            let Some(key) = read(account.store).transpose() else {
                continue;
            };
            let destination = words.get(account.label);
            let mut row = HomeSendOffer {
                label: words.with(service.label, &[("account", &destination)]),
                destination,
                review: String::new(),
                confirmation: None,
                unknown: words.get(sends.unknown),
            };
            let names: Vec<_> = self.selected(service).map(|(_, name, _)| name).collect();
            row.review = match key {
                Err(error) => words.get(accounts::status(Err(error))),
                Ok(token) if !accounts::valid_token(token.trim()) => words.get("reason-token-refused"),
                _ if names.is_empty()
                    || names.len() > service.most_files
                    || self
                        .selected(service)
                        .any(|(_, _, c)| matches!(c, Content::Bytes(b) if b.len() > service.most_text))
                    || names
                        .iter()
                        .enumerate()
                        .any(|(i, n)| names[..i].iter().any(|other| other.eq_ignore_ascii_case(n))) =>
                {
                    words.get("send-limit")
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
                    let audience = words.with(service.audience, &[("account", &who)]);
                    let mut review = format!("{}\n{audience}", pack_word("app-share-page-title"));
                    for (_, name, content) in self.selected(service) {
                        review.push('\n');
                        review.push_str(&listed(words, name, content));
                    }
                    for (heading, lines) in [("send-links", &self.links), ("send-noted", &self.noted)] {
                        if !lines.is_empty() {
                            review.push('\n');
                            review.push_str(&words.get(heading));
                        }
                        for line in lines {
                            review.push('\n');
                            review.extend(line.chars().map(shown));
                        }
                    }
                    if let Some(list) = self.list() {
                        review.push('\n');
                        review.push_str(&words.get("send-list"));
                        for line in list.lines() {
                            review.push('\n');
                            review.extend(line.chars().map(shown));
                        }
                    }
                    self.offers.push(Offer {
                        confirmation: confirmation.clone(),
                        service,
                        unknown: sends.unknown,
                        token: Fingerprint::of_bytes(token.as_bytes()),
                    });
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
                rows = vec![HomeSendOffer {
                    review,
                    ..blocked(sends, words, sends.setup)
                }];
            }
        } else {
            rows.push(blocked(sends, words, sends.setup));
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
    ) -> Result<SendDone, EngineError> {
        let changed = || EngineError::new(ErrorCode::BadInput);
        let offer = self
            .offers
            .iter()
            .find(|offer| offer.confirmation == confirmation)
            .ok_or_else(changed)?;
        let service = offer.service;
        engine.check_online_actions(cancel)?;
        let token = read(service.account.store)?
            .filter(|key| Fingerprint::of_bytes(key.as_bytes()) == offer.token)
            .ok_or_else(changed)?;
        let title = pack_word("app-share-page-title");
        // Compare every file with what was shown before creating anything
        // remotely. What is sent is the copy that was compared, in a file no
        // name leads to.
        let mut files = Vec::new();
        let mut copies = Vec::new();
        for (at, name, content) in self.selected(service) {
            cancel.check()?;
            let copy = nameless().map_err(|e| written(&e))?;
            let (print, mut copy) = held(content, copy, cancel)?;
            if print != self.prints[at] {
                return Err(changed());
            }
            copy.rewind().map_err(|e| written(&e))?;
            copies.push((name.to_owned(), copy));
            files.push(name.to_owned());
        }
        // The confirmation belongs to this one account and these held copies.
        // Keep only their print. A lost reply never starts another upload.
        let mark =
            Fingerprint::of_bytes(&serde_json::to_vec(&(confirmation, &self.prints)).map_err(|_| ErrorCode::Internal)?);
        let step = Step {
            document: Document::Upload {
                service: service.account.name.into(),
            },
            edits: vec![Edit {
                spot: title.clone(),
                before: None,
                after: Some(Text {
                    print: mark.clone(),
                    text: None,
                    bytes: None,
                }),
                at: None,
                needs: vec![],
            }],
            mark,
            relies: vec![],
            created: None,
            staged: None,
        };
        let failed = |_| EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable);
        let store = engine.project_store().and_then(|store| store.lock()).map_err(failed)?;
        let book = store.logbook();
        let change = Change::by_person("upload", title.clone(), vec![step]).map_err(failed)?;
        let id = book.begin(change).map_err(failed)?;
        let permit = book.start(&id, 0).map_err(failed)?;
        let _runs = book.uploading(&id).map_err(failed)?;
        // Other changes go on while this one waits for the network.
        drop(store);
        let sending = Sending {
            permit: &permit,
            engine,
            token: token.trim(),
            title: &title,
            cancel,
        };
        let result = (service.send)(&sending, copies);
        let state = if result.as_ref().is_ok_and(|sent| sent.complete) {
            State::Done
        } else {
            State::Unknown
        };
        let recorded = book.ended(&permit, state).is_ok();
        let (state, message, link, unconfirmed) = match result {
            Ok(sent) if recorded && sent.complete => (SendState::Complete, sent.message, sent.link, sent.unconfirmed),
            Ok(sent) if recorded && permit.check().is_ok() => {
                (SendState::Partial, sent.message, sent.link, sent.unconfirmed)
            }
            Err(error)
                if error.reason == Some(ErrorReason::TokenRefused)
                    || error.reason == Some(ErrorReason::OnlineActionsOff)
                    || error.reason == Some(ErrorReason::OnlineLimited)
                    || error.code == ErrorCode::ResourceLimit =>
            {
                return Err(error);
            }
            // A lost POST response is not evidence that the service did nothing.
            Ok(_) | Err(_) => {
                let dashboard = service.account.dashboard.into();
                (SendState::Unknown, offer.unknown, dashboard, std::mem::take(&mut files))
            }
        };
        files.retain(|name| !unconfirmed.contains(name));
        let args = [
            ("files", files.len().to_string()),
            ("sent", files.join(", ")),
            ("missing", unconfirmed.join(", ")),
        ];
        Ok(SendDone {
            state,
            message: words.with(message, &args.each_ref().map(|(name, value)| (*name, value.as_str()))),
            link,
            files,
        })
    }
}

impl Engine {
    /// Prepare a pack for a person to look at. No request a program can send reaches the yes.
    pub fn review_send(&self, request: &AbilityRequest, cancel: &Cancellation) -> Result<SendReview, EngineError> {
        self.review_send_with(request, cancel, accounts::read)
    }

    pub(crate) fn review_send_with(
        &self,
        request: &AbilityRequest,
        cancel: &Cancellation,
        read: impl Fn(Account) -> Result<Option<String>, EngineError>,
    ) -> Result<SendReview, EngineError> {
        let bad = || EngineError::new(ErrorCode::BadInput);
        let sends = super::find(&request.id)
            .and_then(super::Ability::sends)
            .ok_or_else(bad)?;
        let asked = request.send.as_deref().ok_or_else(bad)?;
        let named = |service: &&Service| service.account.name == asked.to;
        let service = sends.to.iter().find(named).ok_or_else(bad)?;
        if asked.pack.destination.is_some()
            || request.yes.is_some()
            || request.project.is_some()
            || request.url.is_some()
            || request.publish
            || request.document.is_some()
            || !request.answers.is_empty()
            || !request.items.is_empty()
        {
            return Err(bad());
        }
        let words = Words(ibis_core::contract::Language::default());
        let mut review = PackReview::default();
        let source_health = self
            .share_with_review(&asked.pack, cancel, Some(&mut review))?
            .source_health;
        let mut plan = review.sending;
        let only = |account: Account| {
            if account == service.account.store {
                read(account)
            } else {
                Ok(None)
            }
        };
        let offer = plan
            .review(&[sends], self.online_actions_enabled(), words, cancel, only)?
            .pop()
            .ok_or(ErrorCode::Internal)?;
        Ok(SendReview {
            preview: ShownSend {
                message: offer.review,
                ready: offer.confirmation.is_some(),
                files: plan.files_for(service),
            },
            source_health,
            held: offer.confirmation.map(|confirmation| (plan, confirmation)),
        })
    }
}
