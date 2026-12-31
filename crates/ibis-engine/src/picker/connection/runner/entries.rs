//! Saving a proposed reference and citing only its verified, saved record.
use super::*;
use crate::online::{AddRequest, Added, Destination, add_checked};

impl Runner {
    pub(super) fn library_changed(&mut self, cx: &Connection<'_>) {
        self.step(
            cx,
            Input::Library(Some(known::Library {
                reading: crate::picker::next_offer(),
            })),
        );
    }

    pub(super) fn save_entry(
        &mut self,
        cx: &Connection<'_>,
        record: known::Entry,
        confirm: Option<Fingerprint>,
        pdf: Option<known::Dropped>,
        send: bool,
        file: Option<PathBuf>,
    ) {
        let destination = if let Some(path) = &file {
            Destination::Bibtex { path: path.clone() }
        } else {
            match cx.source() {
                Some(settings::LibrarySetting::Bibtex(path)) => Destination::Bibtex { path: path.clone() },
                Some(settings::LibrarySetting::Zotero(_)) if self.session.zotero => {
                    Destination::Library { library: None }
                }
                _ => {
                    self.session.notice = Some(cx.refused(ErrorCode::SourceUnavailable.into()));
                    return;
                }
            }
        };
        let zotero = matches!(destination, Destination::Library { .. });
        let request = AddRequest {
            record: (*record).clone(),
            confirm,
            create: false,
            pdf: pdf.as_ref().map(|file| PathBuf::from(&file.path)),
            destination,
        };
        match add_checked(
            &cx.engine,
            request,
            pdf.as_ref().map(|file| &file.hash),
            &Cancellation::default(),
        )
        .map(|r| r.data)
        {
            Ok(Added::Preview { preview }) => {
                self.session.review = Some(citing::Review {
                    record,
                    preview: *preview,
                    pdf,
                    file,
                })
            }
            Ok(result) => {
                self.session.entry_undo = match &result {
                    Added::Bibtex { undo, .. } | Added::Zotero { undo, .. } => undo.clone(),
                    _ => None,
                };
                let mut receipt = crate::catalogue::addition(Some(cx.language), &result)
                    .unwrap_or_else(|| crate::catalogue::say(cx.language, "picker-online-held-unnamed", &[]));
                if pdf.is_some() && matches!(result, Added::Existing { .. }) {
                    let place = if zotero { "zotero" } else { "file" };
                    receipt.push(' ');
                    receipt.push_str(&crate::catalogue::say(
                        cx.language,
                        "picker-online-pdf-held",
                        &[("where", place)],
                    ));
                }
                self.session.confirmation = Some(receipt);
                self.library_changed(cx);
                if send {
                    self.cite_saved_entry(cx, &result);
                }
            }
            Err(e) => self.session.notice = Some(cx.refused(e)),
        }
    }

    fn cite_saved_entry(&mut self, cx: &Connection<'_>, result: &Added) {
        let saved = match result {
            Added::Existing { record }
            | Added::Bibtex { record, .. }
            | Added::Zotero {
                record: Some(record), ..
            } => Some(record),
            _ => None,
        };
        let row = saved.and_then(|record| {
            let snapshot = cx.engine.snapshot().ok()?;
            let object = snapshot.get(&record.id)?;
            if object.object.as_record()?.csl != record.csl {
                return None;
            }
            crate::picker::row(object, cx.language, Default::default())
        });
        if let Some(row) = row {
            let mut effects = vec![];
            let draft = crate::picker::draft::PickerDraft {
                items: vec![crate::picker::draft::KeptItem::new(
                    &row,
                    &PickerDetails::default(),
                    false,
                )],
                ..Default::default()
            };
            self.session.prepare(draft, &mut effects);
            self.session.ask(&mut effects);
            self.run(cx, effects);
        } else {
            self.session.notice = Some(crate::catalogue::say(
                cx.language,
                "picker-native-citation-unavailable",
                &[],
            ));
        }
    }
}
