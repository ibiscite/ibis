//! Only a bound file button may ask for a path. The matching dialog answer
//! consumes that request before the attachment is resolved again.
use super::*;
use crate::picker::citing::files::{Action, Target};
use crate::preview::PreviewTarget;
use crate::service::{FileChoice, Reach};

pub(super) struct Save {
    pub id: DeliveryId,
    target: Arc<Target>,
    choice: Arc<FileChoice>,
    pdf: bool,
}

fn bibdesk(key: &str) -> String {
    let mut uri = String::from("x-bdsk://");
    for byte in key.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

fn uri(path: &Path) -> Result<String, EngineError> {
    url::Url::from_file_path(path)
        .map(String::from)
        .map_err(|_| ErrorCode::NotFound.into())
}

fn staged_pdf(
    engine: &crate::Engine,
    item: &ibis_core::contract::ItemRef,
    cancel: &Cancellation,
) -> Result<String, EngineError> {
    let (source, revision, _) = engine
        .preview_snapshot(
            PreviewTarget::Item {
                item: crate::request::ItemSelector::Id(item.clone()),
                attachment: None,
            },
            cancel,
        )
        .map_err(|_| ErrorCode::NotFound)?;
    uri(&crate::service::stage_share(engine, &source, &revision)?)
}

impl Runner {
    fn current(&self, cx: &Connection<'_>, target: &Target) -> bool {
        self.session.known.library == Some(target.library)
            && cx
                .engine
                .snapshot()
                .is_ok_and(|s| s.get(&target.item).is_some_and(|o| o.fingerprints.cite == target.cite))
    }

    pub(super) fn drag_file(
        &self,
        cx: &Connection<'_>,
        scene: u64,
        row: usize,
    ) -> Option<ibis_core::contract::picker::PickerDragResult> {
        let target = self.session.drag_file(scene, row)?;
        if !self.current(cx, target) {
            return None;
        }
        let cancel = Cancellation::default().within(Deadline::Read.duration());
        let uri = staged_pdf(&cx.engine, &target.item, &cancel).ok()?;
        Some(ibis_core::contract::picker::PickerDragResult {
            text: target.title.clone(),
            file_uri: Some(uri),
            html: None,
            rtf: None,
        })
    }

    pub(super) fn file(&mut self, cx: &Connection<'_>, target: Arc<Target>, action: Action) {
        if cx.before_practice.is_some() || cx.memory_only_draft {
            return;
        }
        let failure = match &action {
            Action::Highlights => "picker-highlights-unavailable",
            Action::QuickLook => "picker-row-no-local-pdf",
            Action::Open(_) | Action::Save(_) | Action::Read(_) => "picker-reading-changed",
            Action::OpenPdf
            | Action::SavePdf
            | Action::Reveal
            | Action::CopyPath
            | Action::CopyFile
            | Action::ShareFile => "picker-row-no-local-pdf-open",
            _ => "picker-native-request-failed",
        };
        if self.request_file(cx, target, action).is_err() {
            self.session.notice = Some(crate::catalogue::say(cx.language, failure, &[]));
        }
    }

    fn request_file(&mut self, cx: &Connection<'_>, target: Arc<Target>, action: Action) -> Result<(), EngineError> {
        use Action::*;
        let engine = &cx.engine;
        let item = &target.item;
        let say = |id| crate::catalogue::say(cx.language, id, &[]);
        let cancel = Cancellation::default().within(Deadline::Read.duration());
        let open = |uri| PickerTask::Open { uri, page: None };
        if !self.current(cx, &target) {
            return Err(ErrorCode::NotFound.into());
        }
        let id = task_id()?;
        let task = match action {
            Highlights => {
                let mut text = engine.highlight_paragraphs(item, cx.language, &cancel)?;
                if !self.current(cx, &target) {
                    return Err(ErrorCode::NotFound.into());
                }
                if text.is_empty() {
                    text.push(say("picker-highlights-empty"));
                }
                text.insert(0, target.title.clone());
                self.session.reading = Some((say("picker-row-highlights"), text));
                return Ok(());
            }
            Attachments => {
                let files = engine.file_choices(item, &cancel)?;
                if !self.current(cx, &target) {
                    return Err(ErrorCode::NotFound.into());
                }
                if files.is_empty() {
                    self.session.notice = Some(say("picker-no-local-attachments"));
                } else {
                    self.session.show_attachments(target, files);
                }
                return Ok(());
            }
            Open(file) if file.can_open => open(uri(&engine.chosen_file(item, &file, Reach::Open, &cancel)?.path)?),
            Read(file) if file.plain => {
                let chosen = engine.chosen_file(item, &file, Reach::Read, &cancel)?;
                match engine.attachment_words(chosen, &cancel) {
                    Ok(words) if self.current(cx, &target) => self.session.show_reading(target, file, words),
                    Ok(_) => return Err(ErrorCode::NotFound.into()),
                    Err(reason) => self.session.notice = Some(say(reason)),
                }
                return Ok(());
            }
            Read(file) if file.pdf => {
                let file = engine.chosen_file(item, &file, Reach::Read, &cancel)?;
                PickerTask::Read {
                    item: item.clone(),
                    attachment: Some(file.preview),
                    printed: None,
                    words: None,
                }
            }
            Open(_) | Read(_) => return Err(ErrorCode::BadInput.into()),
            SavePdf | Save(_) => {
                if self.save.is_some() {
                    return Err(ErrorCode::BadInput.into());
                }
                let (choice, pdf) = if let Save(file) = action {
                    engine.chosen_file(item, &file, Reach::Open, &cancel)?;
                    (file, false)
                } else {
                    let first = engine
                        .file_choices(item, &cancel)?
                        .into_iter()
                        .find(|f| f.pdf)
                        .ok_or(ErrorCode::NotFound)?;
                    (Arc::new(first), true)
                };
                let task = PickerTask::SaveFile {
                    replace: false,
                    title: say(if pdf {
                        "picker-row-save-pdf-copy"
                    } else {
                        "picker-attachment-save"
                    }),
                    name: choice.name.clone(),
                };
                if !self.current(cx, &target) {
                    return Err(ErrorCode::NotFound.into());
                }
                self.save = Some(self::Save {
                    id: id.clone(),
                    target,
                    choice,
                    pdf,
                });
                self.task(id, task);
                return Ok(());
            }
            QuickLook => {
                let files = engine.quick_look(item, &cancel).map_err(|_| ErrorCode::NotFound)?;
                if files.is_empty() {
                    return Err(ErrorCode::NotFound.into());
                }
                PickerTask::QuickLook {
                    title: say("picker-row-quick-look-pdf"),
                    item: item.clone(),
                    files,
                }
            }
            BibDesk(key) => open(bibdesk(&key)),
            Zotero => open(crate::picker::links::Links::reveal(engine, item, &cancel).ok_or(ErrorCode::NotFound)?),
            ZoteroPdf => open(crate::picker::links::pdf_link(engine, item, true, None, &cancel)?.0),
            CopyFile | ShareFile => {
                let uri = staged_pdf(engine, item, &cancel)?;
                if matches!(action, CopyFile) {
                    PickerTask::CopyFile { uri }
                } else {
                    PickerTask::ShareFile { uri }
                }
            }
            OpenPdf | Reveal | CopyPath => {
                let choice = engine
                    .file_choices(item, &cancel)?
                    .into_iter()
                    .find(|file| file.pdf)
                    .ok_or(ErrorCode::NotFound)?;
                let path = engine.chosen_file(item, &choice, Reach::Open, &cancel)?.path;
                match action {
                    Reveal => PickerTask::Reveal { uri: uri(&path)? },
                    CopyPath => PickerTask::Copy {
                        text: path.to_str().ok_or(ErrorCode::NotFound)?.to_owned(),
                        html: None,
                        rtf: None,
                    },
                    _ => open(uri(&path)?),
                }
            }
        };
        if !self.current(cx, &target) {
            return Err(ErrorCode::NotFound.into());
        }
        self.task(id, task);
        Ok(())
    }

    pub(super) fn save_choice(&mut self, cx: &Connection<'_>, save: Save, answer: PickerOutcome) {
        let path = match answer {
            PickerOutcome::Chosen { path: None } => return,
            PickerOutcome::Chosen { path: Some(path) } => path,
            _ => {
                self.session.notice = Some(crate::catalogue::say(cx.language, "picker-native-request-failed", &[]));
                self.draw();
                return;
            }
        };
        let say = |id| crate::catalogue::say(cx.language, id, &[]);
        let saved = self.current(cx, &save.target).then(|| {
            cx.engine.save_chosen_file(
                &save.target.item,
                &save.choice,
                Path::new(&path),
                false,
                &Cancellation::default(),
            )
        });
        match saved {
            Some(Ok(())) => {
                self.session.confirmation = Some(say(if save.pdf {
                    "picker-row-pdf-copy-saved"
                } else {
                    "picker-attachment-saved"
                }))
            }
            None
            | Some(Err(EngineError {
                code: ErrorCode::NotFound,
                ..
            })) => {
                self.session.notice = Some(say("picker-reading-changed"));
            }
            Some(Err(e)) => self.session.notice = Some(crate::catalogue::error(&e, crate::catalogue::Audience::App)),
        }
        self.draw();
    }
}

#[test]
fn bibdesk_percent_encodes_the_whole_key() {
    assert_eq!(bibdesk("vale:2024/b"), "x-bdsk://vale%3A2024%2Fb");
}
