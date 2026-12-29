use super::*;
use crate::picker::commands::command;
use crate::request::{ItemSelector, ZoteroLinkRequest, ZoteroLinkTarget};
use crate::service::Reach;
use ibis_core::contract::diagnostics::ZoteroRead;
use std::num::NonZeroU32;
use std::sync::Arc;

pub(super) struct LocalPdfs {
    snapshot: Arc<ibis_core::contract::Snapshot>,
    item: ItemRef,
    available: bool,
}

/// The file page last found for a printed page, so typing does not reread the PDF.
pub(super) struct FilePage {
    snapshot: Arc<ibis_core::contract::Snapshot>,
    item: ItemRef,
    printed: NonZeroU32,
    page: NonZeroU32,
}

pub(super) fn link(record: &Record) -> Option<String> {
    let ids = ibis_core::identifier::of_record(record);
    ids.iter()
        .find(|id| id.kind == "url")
        .or_else(|| ids.first())?
        .public_link()
}

/// `x-bdsk://` with the key percent-encoded, for BibDesk to select the entry.
fn bibdesk_link(key: &str) -> String {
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

struct Recording<'a> {
    time: &'a str,
    open: String,
    copy: Option<String>,
}

/// What a row's library offers beyond the record itself.
#[derive(Clone, Copy, Default)]
struct Offers {
    copy_citation: bool,
    copy_ai_question: bool,
    copy_selection: bool,
    zotero: bool,
    pdf: bool,
    attachments: bool,
    page: Option<NonZeroU32>,
    timestamp: bool,
    copy_timestamp: bool,
    quick_look: bool,
    /// macOS, and the library is a `.bib` file BibDesk can open.
    bibdesk: bool,
}

/// Each system's own name for showing a file where it is.
const REVEAL_PDF: &str = match crate::SYSTEM {
    ibis_core::destination::System::Macos => "picker-row-reveal-pdf",
    ibis_core::destination::System::Windows => "picker-row-reveal-pdf-windows",
    _ => "picker-row-reveal-pdf-linux",
};

/// Where a command stands: with the row's own, or in a named submenu.
#[derive(Clone, Copy, PartialEq)]
enum Menu {
    Root,
    Copy,
    Files,
}

struct Offered {
    id: PickerRowAction,
    label: &'static str,
    menu: Menu,
}

/// Every command a row can have, in its order. A new one is a line here and its effect in `run_row_action`.
fn commands(row: &PickerRow, record: &Record, offers: Offers) -> impl Iterator<Item = Offered> {
    use Menu::{Copy, Files, Root};
    use PickerRowAction::*;
    let Offers {
        copy_citation,
        copy_ai_question,
        copy_selection,
        zotero,
        pdf,
        attachments,
        page,
        timestamp,
        copy_timestamp,
        quick_look,
        bibdesk,
    } = offers;
    let has_link = link(record).is_some();
    [
        (OpenPreview, "preview-open", Root, pdf),
        (Highlights, "picker-row-highlights", Root, zotero),
        (
            OpenAtPage,
            command(PickerActionId::OpenAtPage).label,
            Root,
            pdf && page.is_some(),
        ),
        (OpenAtTimestamp, "picker-row-open-at-timestamp", Root, timestamp),
        (OpenLink, "picker-row-open-link", Root, has_link),
        (
            CopyCitation,
            crate::keys::label_id(PickerActionId::Copy),
            Copy,
            copy_citation,
        ),
        (CopyEntry, "picker-copy-entry", Copy, true),
        (CopyKey, "picker-native-copy-key", Copy, row.citation_key.is_some()),
        (
            CopyDoi,
            "picker-row-copy-doi",
            Copy,
            ibis_core::identifier::record_doi(record).is_some(),
        ),
        (CopyLink, "picker-row-copy-link", Copy, has_link),
        (CopyAtTimestamp, "picker-row-copy-at-timestamp", Copy, copy_timestamp),
        (CopySelection, "picker-row-copy-selection", Copy, copy_selection),
        (CopyAiQuestion, "picker-row-copy-ai-question", Copy, copy_ai_question),
        (CopyBibtex, "picker-row-copy-bibtex", Copy, true),
        (CopyRis, "picker-row-copy-ris", Copy, true),
        (CopyCslJson, "picker-row-copy-csl-json", Copy, true),
        (Attachments, "picker-row-attachments", Files, attachments),
        (OpenPdf, "picker-row-open-pdf", Files, pdf),
        (OpenPdfInZotero, "picker-row-open-pdf-in-zotero", Files, pdf && zotero),
        (
            QuickLookPdf,
            command(PickerActionId::QuickLookPdf).label,
            Files,
            quick_look,
        ),
        (SavePdfCopy, "picker-row-save-pdf-copy", Files, pdf),
        (RevealPdf, REVEAL_PDF, Files, pdf),
        (CopyPdfPath, "picker-row-copy-pdf-path", Files, pdf),
        (
            RevealInZotero,
            command(PickerActionId::RevealInZotero).label,
            Root,
            zotero,
        ),
        (
            ShowInBibdesk,
            "picker-row-show-in-bibdesk",
            Root,
            bibdesk && row.citation_key.is_some(),
        ),
    ]
    .into_iter()
    .filter_map(|(id, label, menu, available)| available.then_some(Offered { id, label, menu }))
}

const SELECTION: &str = "selection";

impl PickerSession {
    /// Never choose a lookup result or copy a shelf entry on behalf of a personal action.
    fn selection_name(&self, row: &PickerRow, object: &SnapshotObject) -> Option<&'static str> {
        if self.highlight.as_ref() != Some(&row.id)
            || !row.is_reference()
            || self.online.awaits_choice(&row.id)
            || row.cite != object.fingerprints.cite
        {
            return None;
        }
        let name = crate::outputs::template(SELECTION)?.name.as_str();
        (!name.chars().any(ibis_core::model::is_hidden)).then_some(name)
    }

    /// The row's display title can be a private source key, and its byline
    /// can include a search hit. Read only named fields of the work on screen.
    fn question_reference(&self, snapshot: &Snapshot) -> Option<(&ItemRef, serde_json::Value)> {
        let row = self.reference_target()?;
        let pending = self.pending();
        let [entry] = pending.as_slice() else { return None };
        if entry.row.id != row.id || entry.row.cite != row.cite {
            return None;
        }
        let item = self
            .online
            .lookup()
            .and_then(|s| s.get(&row.id))
            .or_else(|| snapshot.get(&row.id))?;
        if item.fingerprints.cite != row.cite {
            return None;
        }
        let record = item.object.as_record()?;
        let fields = ibis_core::citable::CitableFields::for_shared_file(
            ["title", "author", "issued", "container-title", "publisher"]
                .into_iter()
                .filter_map(|name| Some((name.to_owned(), record.csl.get(name)?.clone())))
                .collect(),
        );
        let summary = ibis_core::summary::RecordSummary::citable(&fields);
        let doi = ibis_core::identifier::record_doi(record).filter(|doi| !doi.chars().any(ibis_core::model::is_hidden));
        let key = record
            .citation_key()
            .ok()
            .flatten()
            .filter(|key| key.chars().all(|c| c.is_alphanumeric() || "-_.:+".contains(c)));
        if summary.title.is_none() && doi.is_none() && key.is_none() {
            return None;
        }
        let mut reference = serde_json::Map::new();
        for (name, value) in [
            ("title", summary.title),
            ("year", summary.year),
            ("venue", summary.container),
            ("doi", doi),
            ("citekey", key.map(str::to_owned)),
        ] {
            if let Some(value) = value {
                reference.insert(name.into(), value.into());
            }
        }
        if !summary.authors.is_empty() {
            reference.insert(
                "authors".into(),
                summary.authors.into_iter().map(|author| author.name).collect(),
            );
        }
        Some((&row.id, serde_json::Value::Object(reference)))
    }

    /// BibDesk opens `.bib` files on macOS; it selects an entry by key.
    fn bibdesk_rows(&self) -> bool {
        crate::SYSTEM == ibis_core::destination::System::Macos
            && self.opening.library.as_ref().is_some_and(|library| {
                matches!(library.kind, LibraryKind::File)
                    && library
                        .file
                        .as_deref()
                        .and_then(|file| std::path::Path::new(file).extension())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
            })
    }

    fn zotero_rows(&self) -> bool {
        self.opening
            .library
            .as_ref()
            .is_some_and(|library| matches!(library.kind, LibraryKind::Zotero))
    }

    /// The file page to open for printed page `printed` of `item`'s PDF: from
    /// its page labels or a learned offset, else the printed number itself.
    pub(super) fn file_page(&mut self, engine: &Engine, item: &ItemRef, printed: NonZeroU32) -> NonZeroU32 {
        let Ok(snapshot) = engine.snapshot() else {
            return printed;
        };
        if let Some(known) = &self.file_page
            && known.item == *item
            && known.printed == printed
            && Arc::ptr_eq(&known.snapshot, &snapshot)
        {
            return known.page;
        }
        let page = engine
            .printed_page(
                item,
                &printed.to_string(),
                self.pdf_places.as_ref(),
                &Cancellation::default(),
            )
            .unwrap_or(printed);
        self.file_page = Some(FilePage {
            snapshot,
            item: item.clone(),
            printed,
            page,
        });
        page
    }

    /// Where the picker keeps learned page offsets, while Recent citations is on.
    pub(crate) fn set_pdf_places(&mut self, places: Option<crate::picker::PdfPlaces>) {
        if self.pdf_places != places {
            self.file_page = None;
        }
        self.pdf_places = places;
    }

    /// A preview taught a new offset: find printed pages again.
    pub(crate) fn forget_file_pages(&mut self) {
        self.file_page = None;
    }

    pub(super) fn quick_look_available(&mut self, engine: &Engine) -> bool {
        if !crate::keys::available(PickerActionId::QuickLookPdf, crate::SYSTEM)
            || self.practice
            || !self.opening.ready()
        {
            return false;
        }
        let (Some(item), Ok(snapshot)) = (self.reference_target().map(|row| &row.id), engine.snapshot()) else {
            return false;
        };
        if let Some(known) = &self.local_pdfs
            && known.item == *item
            && Arc::ptr_eq(&known.snapshot, &snapshot)
        {
            return known.available;
        }
        let zotero = engine.libraries().ok().and_then(|sources| {
            sources
                .libraries
                .into_iter()
                .find(|source| source.id == item.library)?
                .zotero_read
        });
        let available = match zotero {
            // Reading a live item's children can wait on Zotero's refresh.
            // Resolve its attachments when the reader asks to see them.
            Some(ZoteroRead::Live) => true,
            Some(ZoteroRead::Cached) => false,
            Some(ZoteroRead::Closed) => engine
                .reference_pdfs(item, Reach::Read, &Cancellation::default())
                .is_ok_and(|pdfs| !pdfs.is_empty()),
            None => snapshot.objects().iter().any(|object| {
                let LibraryObject::Attachment(attachment) = &object.object else {
                    return false;
                };
                attachment.availability == Availability::OnDisk && pdf_parent(&object.object) == Some(item)
            }),
        };
        self.local_pdfs = Some(LocalPdfs {
            snapshot,
            item: item.clone(),
            available,
        });
        available
    }

    // Word exposes a toolbar for the highlighted result only. Check this
    // same scope on dispatch, including commands that bypass the normal menu.
    fn row_allowed(&self, item: &ItemRef, action: PickerRowAction) -> bool {
        !self.word_pane()
            || (self.highlight.as_ref() == Some(item)
                && matches!(action, PickerRowAction::CopyCitation | PickerRowAction::OpenPdf))
    }

    // A row command names an item, not an occurrence. Never guess which of
    // two citations to follow, or open a link changed since the row was shown.
    fn row_recording<'a>(entries: &'a [PickerEntry], object: &SnapshotObject) -> Option<Recording<'a>> {
        let record = object.object.as_record()?;
        let mut matches = entries.iter().filter(|entry| entry.row.id == record.id);
        let entry = matches.next()?;
        if matches.next().is_some() || entry.row.cite != object.fingerprints.cite {
            return None;
        }
        let locator = entry.details.locator.as_ref()?;
        Some(Recording {
            time: &locator.value,
            open: ibis_core::identifier::recording_link(record, locator)?,
            copy: ibis_core::identifier::shared_recording_link(record, locator),
        })
    }

    fn row_page(entries: &[PickerEntry], item: &ItemRef) -> Option<NonZeroU32> {
        entries.iter().find_map(|entry| {
            let locator = entry.details.locator.as_ref()?;
            (&entry.row.id == item && locator.term == LocatorTerm::Page)
                .then(|| locator.value.parse().ok())
                .flatten()
        })
    }

    pub(super) fn row_menus(
        &self,
        engine: &Engine,
        sections: &[PickerSection],
        actions: &[PickerAction],
        entries: &[PickerEntry],
    ) -> Vec<PickerRowMenu> {
        let Ok(snapshot) = engine.snapshot() else {
            return Vec::new();
        };
        let mut files = HashMap::<_, RowFiles>::new();
        if !self.zotero_rows() {
            for object in snapshot.objects() {
                if let Some(parent) = file_parent(&object.object) {
                    files.entry(parent).or_default().add(&object.object);
                }
            }
        }
        self.row_menus_with_files(engine, &snapshot, sections, actions, entries, |item| {
            files.get(item).copied().unwrap_or_default()
        })
    }

    fn row_menus_with_files(
        &self,
        engine: &Engine,
        snapshot: &Snapshot,
        sections: &[PickerSection],
        actions: &[PickerAction],
        entries: &[PickerEntry],
        files: impl Fn(&ItemRef) -> RowFiles,
    ) -> Vec<PickerRowMenu> {
        let zotero = self.zotero_rows();
        let bibdesk = self.bibdesk_rows();
        let online = self.offered_online(engine);
        let copy_citation = !self.is_editor() && self.format().is_some();
        let question = self.question_reference(snapshot).map(|(id, _)| id);
        let mut menus: Vec<PickerRowMenu> = Vec::new();

        let selected = self.reference_target().map(|row| &row.id);
        let menu_actions: Vec<_> = actions.iter().filter(|a| a.enabled && command(a.id).menu).collect();
        let selected_on_shelf = self.reference_target().filter(|row| self.shelf_only(&row.id));
        let rows = sections
            .iter()
            .flat_map(|section| &section.rows)
            .filter(|row| row.is_reference())
            .chain(selected_on_shelf)
            .filter_map(|row| {
                let lookup = self.online.lookup().and_then(|snapshot| snapshot.get(&row.id));
                let object = lookup.or_else(|| snapshot.get(&row.id))?;
                let LibraryObject::Record(record) = &object.object else {
                    return None;
                };
                let local = self.local_pdfs.as_ref().is_some_and(|pdfs| {
                    pdfs.available && pdfs.item == row.id && std::ptr::eq(pdfs.snapshot.as_ref(), snapshot)
                });
                let files = files(&row.id);
                let pdf = lookup.is_none() && (zotero || files.pdf);
                let recording = Self::row_recording(entries, object);
                let selection = self.selection_name(row, object);
                let commands = online
                    .iter()
                    .filter_map(|&id| {
                        let spec = command(id);
                        lookup.and(spec.destination).map(|id| Offered {
                            id,
                            label: spec.label,
                            menu: Menu::Root,
                        })
                    })
                    .chain(commands(
                        row,
                        record,
                        Offers {
                            copy_citation,
                            copy_ai_question: question == Some(&row.id),
                            copy_selection: selection.is_some(),
                            zotero: zotero && lookup.is_none(),
                            pdf,
                            attachments: lookup.is_none() && (zotero || files.choose),
                            page: pdf.then(|| Self::row_page(entries, &row.id)).flatten(),
                            timestamp: recording.is_some(),
                            copy_timestamp: recording.as_ref().is_some_and(|at| at.copy.is_some()),
                            quick_look: local,
                            bibdesk: bibdesk && lookup.is_none(),
                        },
                    ))
                    .filter(|offered| self.row_allowed(&row.id, offered.id))
                    .collect::<Vec<_>>();
                let mut groups = Vec::new();
                for commands in commands.chunk_by(|a, b| a.menu == b.menu) {
                    let key = match commands[0].menu {
                        Menu::Root => None,
                        Menu::Copy => Some("picker-native-copy"),
                        Menu::Files => Some("picker-row-files"),
                    };
                    groups.push(PickerRowGroup {
                        label: key.map(|label| crate::catalogue::say(self.language, label, &[])),
                        commands: commands
                            .iter()
                            .map(|&Offered { id, label, .. }| PickerRowCommand {
                                id,
                                label: match (id, &recording, selection) {
                                    (PickerRowAction::CopySelection, _, Some(name)) => {
                                        crate::catalogue::say(self.language, label, &[("name", name)])
                                    }
                                    (
                                        PickerRowAction::OpenAtTimestamp | PickerRowAction::CopyAtTimestamp,
                                        Some(at),
                                        _,
                                    ) => crate::catalogue::say(self.language, label, &[("time", at.time)]),
                                    _ => crate::catalogue::say(self.language, label, &[]),
                                },
                            })
                            .collect(),
                    });
                }

                (!groups.is_empty()).then(|| (row.id.clone(), groups))
            });
        for (item, groups) in rows {
            // A context click need not change the selection (AppKit). Offer
            // only edits bound to this row, keeping the screen's revision.
            let actions: Vec<_> = menu_actions
                .iter()
                .filter(|a| a.edit_target.as_ref().is_none_or(|target| target.item == item))
                .map(|action| {
                    let spec = command(action.id);
                    let label = match spec.remove {
                        Some(remove) if selected != Some(&item) => crate::catalogue::say(
                            self.language,
                            if self.added_index(&item, None).is_some() {
                                remove
                            } else {
                                spec.label
                            },
                            &[],
                        ),
                        _ => action.label.clone(),
                    };
                    PickerMenuAction { id: action.id, label }
                })
                .collect();
            match menus
                .iter_mut()
                .find(|menu| menu.groups == groups && menu.actions == actions)
            {
                Some(menu) => menu.items.push(item),
                None => menus.push(PickerRowMenu {
                    items: vec![item],
                    actions,
                    groups,
                }),
            }
        }
        menus
    }

    /// Where a typed or pasted identifier leads when the library has no row for it.
    pub(super) fn typed_link(&self) -> Option<String> {
        let query = self.reference_query().trim();
        if query.len() > 512 || query.chars().any(|c| c.is_control() || ibis_core::model::is_hidden(c)) {
            return None;
        }
        ibis_core::identifier::open_link(query).or_else(|| crate::online::legal::case_link(query))
    }

    /// Opens the paper: its PDF in Ibis's Reader, else its page on the web or in Zotero.
    pub(super) fn open_reference(
        &mut self,
        engine: &Engine,
        item: Option<ItemRef>,
    ) -> Result<PickerState, EngineError> {
        use PickerRowAction::{OpenPdf, OpenPreview};
        let cancel = Cancellation::default();
        let item = item.or_else(|| self.reference_target().map(|row| row.id.clone()));
        let uri = match &item {
            None if self.practice || self.palette_input().is_some() => None,
            None => self.typed_link(),
            Some(item) => {
                if engine
                    .reference_pdf_paths(item, Reach::Open, &cancel)
                    .is_ok_and(|pdfs| !pdfs.is_empty())
                {
                    let action = if self.word_pane() { OpenPdf } else { OpenPreview };
                    return self.run_row_action(engine, item, action);
                }
                let found = self.online.lookup().and_then(|snapshot| snapshot.get(item));
                match found.map(|found| &found.object) {
                    Some(LibraryObject::Record(record)) => {
                        link(record).or_else(|| crate::online::legal::record_case_link(&record.csl))
                    }
                    _ => super::palette::Links::for_reference(engine, Some(item), None, &cancel).open,
                }
            }
        };
        if uri.is_none() && item.is_some() {
            self.set_remark(crate::catalogue::say(self.language, "home-no-reference-link", &[]));
        }
        let mut state = self.state(engine);
        state.effect = uri.map(|uri| PickerEffect::Open { uri, page: None });
        Ok(state)
    }

    pub(super) fn run_row_action(
        &mut self,
        engine: &Engine,
        item: &ItemRef,
        action: PickerRowAction,
    ) -> Result<PickerState, EngineError> {
        use PickerRowAction::*;
        if self.practice || !self.opening.ready() || self.palette_input().is_some() || !self.row_allowed(item, action) {
            return Err(ErrorCode::Usage.into());
        }
        // Reject a stale menu before it can even choose a different online result.
        let snapshot = engine.snapshot()?;
        let question = if action == CopyAiQuestion {
            let (target, reference) = self.question_reference(&snapshot).ok_or(ErrorCode::BadInput)?;
            if target != item {
                return Err(ErrorCode::BadInput.into());
            }
            Some(reference)
        } else {
            None
        };
        // Reading about a work is how one is chosen; taking it along is not.
        let takes = action.copies() && !matches!(action, CopyLink | CopyAtTimestamp);
        if takes && self.chooses_first(engine, Some(item))? {
            return Ok(self.state(engine));
        }
        let row = self
            .rows()
            .chain(self.added().map(|(row, _)| row))
            .find(|row| &row.id == item)
            .ok_or(ErrorCode::NotFound)?;
        let lookup = self.online.lookup().and_then(|snapshot| snapshot.get(item));
        if let Some(command) = crate::picker::commands::ALL
            .iter()
            .copied()
            .find(|&id| command(id).destination == Some(action))
        {
            if lookup.is_none() || !self.offered_online(engine).contains(&command) {
                return Err(ErrorCode::BadInput.into());
            }
            self.run_online(engine, command, None)?;
            return Ok(self.state(engine));
        }
        let object = lookup.or_else(|| snapshot.get(item)).ok_or(ErrorCode::NotFound)?;
        let LibraryObject::Record(record) = &object.object else {
            return Err(ErrorCode::NotFound.into());
        };
        let zotero = self.zotero_rows() && lookup.is_none();
        let mut files = RowFiles::default();
        if !zotero && lookup.is_none() {
            for object in snapshot.objects() {
                if file_parent(&object.object) == Some(item) {
                    files.add(&object.object);
                }
            }
        }
        let pdf = zotero || files.pdf;
        let entries = self.pending();
        let page = Self::row_page(&entries, item);
        let quick_look = self
            .local_pdfs
            .as_ref()
            .is_some_and(|pdfs| pdfs.available && &pdfs.item == item && Arc::ptr_eq(&pdfs.snapshot, &snapshot));
        let recording = Self::row_recording(&entries, object);
        let offers = Offers {
            copy_citation: !self.is_editor() && self.format().is_some(),
            copy_ai_question: question.is_some(),
            copy_selection: self.selection_name(row, object).is_some(),
            zotero,
            pdf,
            attachments: zotero || files.choose,
            page,
            timestamp: recording.is_some(),
            copy_timestamp: recording.as_ref().is_some_and(|at| at.copy.is_some()),
            quick_look,
            bibdesk: self.bibdesk_rows() && lookup.is_none(),
        };
        // The flag's page is offered on its card, not in the row's menu.
        let flagged = if action == OpenFlagged {
            let page = row.flag.as_ref().and_then(|_| {
                let status = engine.online_status();
                let retracted = engine
                    .zotero_reading_now()
                    .is_some_and(|zotero| zotero.retracted(&record.id));
                super::super::flag(status.as_deref(), record, retracted, self.language)?.1
            });
            Some(page.ok_or(ErrorCode::NotFound)?)
        } else if !commands(row, record, offers).any(|offered| offered.id == action) {
            return Err(ErrorCode::BadInput.into());
        } else {
            None
        };
        let cancel = Cancellation::default();
        let effect = match action {
            CopyCitation => PickerEffect::CopyCitation {
                content: self.copy_row(engine, row)?,
            },
            OpenFlagged => PickerEffect::Open {
                uri: flagged.ok_or(ErrorCode::NotFound)?,
                page: None,
            },
            OpenPdf | OpenPdfInZotero if row.sentence.is_some() && self.passage_locations.contains_key(item) => {
                let (attachment, physical) = self
                    .passage_locations
                    .get(item)
                    .and_then(|p| p.source.as_ref())
                    .ok_or(ErrorCode::NotFound)?;
                let page = physical.and_then(NonZeroU32::new);
                let in_zotero = action == OpenPdfInZotero;
                PickerEffect::Open {
                    uri: engine.passage_pdf(item, attachment, in_zotero, page, &cancel)?,
                    page: if in_zotero { None } else { page },
                }
            }
            OpenPreview | QuickLookPdf if row.sentence.is_some() && self.passage_locations.contains_key(item) => {
                PickerEffect::Preview {
                    item: item.clone(),
                    printed: None,
                    words: self.words_for(item),
                }
            }
            Attachments => {
                let files = engine.picker_attachments(item, &cancel)?;
                let words = |key| crate::catalogue::say(self.language, key, &[]);
                if files.is_empty() {
                    self.set_remark(words("picker-no-local-attachments"));
                    return Ok(self.state(engine));
                }
                PickerEffect::Attachments {
                    item: item.clone(),
                    files,
                    read: words("picker-attachment-read"),
                    open: words("picker-attachment-open"),
                    save: words("picker-attachment-save"),
                }
            }
            // Zotero's reader is its own action; this one is the system's PDF app.
            OpenPdf | RevealPdf | CopyPdfPath | SavePdfCopy if zotero || action != OpenPdf => {
                let Some(path) = engine
                    .reference_pdf_paths(item, Reach::Open, &cancel)?
                    .into_iter()
                    .next()
                else {
                    self.set_remark(crate::catalogue::say(
                        self.language,
                        "picker-row-no-local-pdf-open",
                        &[],
                    ));
                    return Ok(self.state(engine));
                };
                let uri = || {
                    url::Url::from_file_path(&path)
                        .map(String::from)
                        .map_err(|()| EngineError::from(ErrorCode::NotFound))
                };
                match action {
                    RevealPdf => PickerEffect::Reveal { uri: uri()? },
                    CopyPdfPath => PickerEffect::Copy {
                        text: path.to_str().ok_or(ErrorCode::NotFound)?.to_owned(),
                    },
                    SavePdfCopy => PickerEffect::SaveCopy {
                        item: item.clone(),
                        name: crate::service::reference_file_name(record, &path),
                    },
                    _ => PickerEffect::Open {
                        uri: uri()?,
                        page: None,
                    },
                }
            }
            OpenPdfInZotero => PickerEffect::Open {
                uri: super::palette::pdf_link(engine, item, true, None, &cancel)?.0,
                page: None,
            },
            OpenAtTimestamp => PickerEffect::Open {
                uri: recording.ok_or(ErrorCode::BadInput)?.open,
                page: None,
            },
            OpenLink => PickerEffect::Open {
                uri: link(record).ok_or(ErrorCode::NotFound)?,
                page: None,
            },
            ShowInBibdesk => PickerEffect::Open {
                uri: bibdesk_link(row.citation_key.as_deref().ok_or(ErrorCode::NotFound)?),
                page: None,
            },
            QuickLookPdf => {
                let uris = engine.reference_pdfs(item, Reach::Read, &cancel)?;
                if uris.is_empty() {
                    if let Some(pdfs) = &mut self.local_pdfs
                        && &pdfs.item == item
                    {
                        pdfs.available = false;
                    }
                    self.set_remark(crate::catalogue::say(self.language, "picker-row-no-local-pdf", &[]));
                    return Ok(self.state(engine));
                }
                PickerEffect::QuickLook { uris }
            }
            Highlights => PickerEffect::Highlights {
                value: engine.picker_highlights(row, self.language, &cancel),
            },
            OpenPreview => PickerEffect::Preview {
                item: item.clone(),
                printed: page.map(|page| page.to_string()),
                words: self.words_for(item),
            },
            OpenPdf | OpenAtPage => {
                let (uri, page) = super::palette::pdf_link(
                    engine,
                    item,
                    zotero,
                    if action == OpenAtPage {
                        page.map(|page| self.file_page(engine, item, page))
                    } else {
                        None
                    },
                    &cancel,
                )?;
                PickerEffect::Open { uri, page }
            }
            RevealInZotero => {
                let request = ZoteroLinkRequest {
                    item: ItemSelector::Id(item.clone()),
                    target: ZoteroLinkTarget::Reveal {},
                };
                PickerEffect::Open {
                    uri: engine.zotero_link(&request, &cancel)?.value.uri,
                    page: None,
                }
            }
            _ => {
                let text = match action {
                    CopyKey => row.citation_key.clone(),
                    CopyDoi => ibis_core::identifier::record_doi(record),
                    CopyLink => link(record),
                    CopyAtTimestamp => recording.and_then(|at| at.copy),
                    CopyAiQuestion => question.and_then(|reference| {
                        crate::catalogue::text_in(
                            self.language,
                            "picker-ai-question",
                            None,
                            &[("reference", &reference.to_string())],
                        )
                    }),
                    CopyBibtex | CopyRis | CopyCslJson | CopySelection => {
                        let format = match action {
                            CopySelection => SELECTION,
                            CopyRis => "ris",
                            CopyCslJson => "csl-json",
                            _ => "bibtex",
                        };
                        let draft = super::super::citation_draft([(row, &PickerDetails::default())], format, false);
                        let request = crate::citations::draft_request(draft).map_err(|_| ErrorCode::BadInput)?;
                        let text = engine
                            .prepare_picker_citation(&request, self.online.lookup(), &cancel)?
                            .result()
                            .copy_content(1)
                            .map(|content| content.text.to_owned());
                        if action == CopySelection && text.is_none() {
                            self.set_remark(crate::catalogue::say(
                                self.language,
                                "picker-selection-unavailable",
                                &[],
                            ));
                            return Ok(self.state(engine));
                        }
                        text
                    }
                    CopyEntry => {
                        // Rich, as Return copies it, so the italics come along.
                        let format = self.format().ok_or(ErrorCode::BadInput)?;
                        let Some(entry) = super::super::bibliography(
                            engine,
                            &mut super::super::Entries::default(),
                            [row],
                            &format,
                            false,
                            self.choices.citation_locale.as_deref(),
                            self.language,
                            self.online.lookup(),
                        ) else {
                            self.set_remark(crate::catalogue::say(self.language, "picker-peek-no-entry", &[]));
                            return Ok(self.state(engine));
                        };
                        let rich = !self.choices.plain_references;
                        let mut state = self.state(engine);
                        state.effect = Some(PickerEffect::CopyCitation {
                            content: PickerDragResult {
                                text: entry.content.text,
                                html: entry.html.filter(|_| rich),
                                rtf: entry.rtf.filter(|_| rich),
                            },
                        });
                        return Ok(state);
                    }
                    // Run above: only a command that copies text gets here.
                    _ => return Err(ErrorCode::Usage.into()),
                }
                .ok_or(ErrorCode::NotFound)?;
                PickerEffect::Copy { text }
            }
        };
        let mut state = self.state(engine);
        state.effect = Some(effect);
        Ok(state)
    }

    /// The row whose files may be used now: a library's own, still on screen.
    fn attachment_row(&self, item: &ItemRef) -> Result<&PickerRow, EngineError> {
        if self.practice
            || !self.opening.ready()
            || self.palette_input().is_some()
            || !self.row_allowed(item, PickerRowAction::Attachments)
            || self.online.lookup().is_some_and(|lookup| lookup.get(item).is_some())
        {
            return Err(ErrorCode::Usage.into());
        }
        self.rows()
            .chain(self.added().map(|(row, _)| row))
            .find(|row| &row.id == item)
            .ok_or_else(|| ErrorCode::Usage.into())
    }

    /// Show an attachment's words in Ibis. The original opens only by its own command.
    /// A turn shows more of what was read when the view opened.
    pub(super) fn read_attachment(
        &mut self,
        engine: &Engine,
        item: &ItemRef,
        attachment: &str,
        part: Option<u32>,
    ) -> Result<PickerState, EngineError> {
        let kept = self.reading.take();
        let reference = &self.attachment_row(item)?.title;
        let reading = if part.is_none() {
            engine.clean_reading(item, reference, attachment, &Cancellation::default())
        } else {
            kept.filter(|kept| kept.serves(engine, item, attachment))
                .unwrap_or_else(|| crate::service::CleanReading::changed(item, reference, attachment))
        };
        let value = reading.view(part, self.language);
        self.reading = value.position.is_some().then_some(reading);
        let mut state = self.state(engine);
        state.effect = Some(PickerEffect::Reading { value });
        Ok(state)
    }

    pub(super) fn use_attachment(
        &mut self,
        engine: &Engine,
        item: &ItemRef,
        attachment: &str,
        save: Option<(&str, bool)>,
    ) -> Result<PickerState, EngineError> {
        self.attachment_row(item)?;
        let cancel = Cancellation::default();
        if let Some((destination, replace)) = save {
            engine.save_attachment_copy(item, attachment, std::path::Path::new(destination), replace, &cancel)?;
            self.set_remark(crate::catalogue::say(self.language, "picker-attachment-saved", &[]));
            return Ok(self.state(engine));
        }
        let uri = engine.open_attachment(item, attachment, &cancel)?;
        let mut state = self.state(engine);
        state.effect = Some(PickerEffect::Open { uri, page: None });
        Ok(state)
    }

    /// Save a copy of the row's PDF where the person chose, and say so.
    pub(super) fn save_pdf_copy(
        &mut self,
        engine: &Engine,
        item: &ItemRef,
        destination: &str,
        replace: bool,
    ) -> Result<PickerState, EngineError> {
        if self.practice || !self.opening.ready() {
            return Err(ErrorCode::Usage.into());
        }
        engine.save_pdf_copy(
            item,
            std::path::Path::new(destination),
            replace,
            &Cancellation::default(),
        )?;
        self.set_remark(crate::catalogue::say(self.language, "picker-row-pdf-copy-saved", &[]));
        Ok(self.state(engine))
    }
}

/// Keep the direct shortcuts for a lone PDF. Zotero's children are
/// deliberately unknown until the person asks, so it always gets a chooser.
#[derive(Default, Clone, Copy)]
struct RowFiles {
    pdf: bool,
    choose: bool,
}

impl RowFiles {
    fn add(&mut self, object: &LibraryObject) {
        let pdf = pdf_parent(object).is_some();
        self.choose |= self.pdf || !pdf;
        self.pdf |= pdf;
    }
}

fn file_parent(object: &LibraryObject) -> Option<&ItemRef> {
    match object {
        LibraryObject::Attachment(attachment) if attachment.availability != Availability::Online => {
            attachment.parent.as_ref()
        }
        _ => None,
    }
}

fn pdf_parent(object: &LibraryObject) -> Option<&ItemRef> {
    match object {
        LibraryObject::Attachment(attachment)
            if attachment.media_type.eq_ignore_ascii_case("application/pdf")
                && attachment.availability != ibis_core::contract::Availability::Online =>
        {
            attachment.parent.as_ref()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
