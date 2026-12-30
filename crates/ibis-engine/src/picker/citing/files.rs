//! File menus use only the library's published metadata. Never ask Zotero
//! about children, or touch a file, while someone is typing.
use super::*;
use crate::service::FileChoice;
use ibis_core::contract::{Availability, Fingerprint, LibraryId, LibraryObject, picker::PickerRow};
use std::collections::{HashMap, HashSet};

#[test]
fn pdf_actions_require_both_the_file_and_the_native_handler() {
    let mut desk = super::random::Desk::new("@book{atlas, title={Quartz Atlas}, year={2021}}");
    let screen = desk.search("quartz");
    let paper = &screen.citation[0].row;
    let session = &mut desk.session;
    for pdf in [false, true] {
        session.files.local.insert(paper.id.clone(), (pdf, false));
        for (copy, share) in [(false, false), (true, false), (false, true), (true, true)] {
            session.copy_file = copy;
            session.share_file = share;
            assert_eq!(session.file_press(paper, Action::CopyFile).is_some(), pdf && copy);
            assert_eq!(session.file_press(paper, Action::ShareFile).is_some(), pdf && share);
        }
    }
}

#[derive(Default)]
pub(in crate::picker) struct Files {
    zotero: HashSet<LibraryId>,
    bibdesk: HashSet<LibraryId>,
    local: HashMap<ItemRef, (bool, bool)>,
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) struct Target {
    pub item: ItemRef,
    pub cite: Fingerprint,
    pub title: String,
    pub library: known::Library,
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) enum Action {
    Highlights,
    Attachments,
    QuickLook,
    OpenPdf,
    ZoteroPdf,
    Reveal,
    CopyPath,
    SavePdf,
    CopyFile,
    ShareFile,
    Zotero,
    BibDesk(String),
    Open(Arc<FileChoice>),
    Read(Arc<FileChoice>),
    Save(Arc<FileChoice>),
}

pub(in crate::picker) struct Attachments {
    pub target: Arc<Target>,
    pub files: Vec<Arc<FileChoice>>,
}

impl Files {
    pub(in crate::picker) fn index(engine: &crate::Engine) -> Self {
        let mut index = Self::default();
        if let Ok(list) = engine.libraries() {
            for info in list.libraries {
                if info.zotero.is_some() {
                    index.zotero.insert(info.id);
                } else if crate::SYSTEM == ibis_core::destination::System::Macos
                    && engine
                        .file_path(&info.id)
                        .ok()
                        .flatten()
                        .and_then(|p| p.extension().map(|e| e.eq_ignore_ascii_case("bib")))
                        == Some(true)
                {
                    index.bibdesk.insert(info.id);
                }
            }
        }
        if let Ok(snapshot) = engine.snapshot() {
            for source in snapshot.objects() {
                if let LibraryObject::Attachment(file) = &source.object
                    && file.availability != Availability::Online
                    && let Some(parent) = &file.parent
                {
                    let (pdf, choose) = index.local.entry(parent.clone()).or_default();
                    let new_pdf = file.media_type.eq_ignore_ascii_case("application/pdf");
                    *choose |= *pdf || !new_pdf;
                    *pdf |= new_pdf;
                }
            }
        }
        index
    }
}

impl Session {
    pub(in crate::picker) fn show_attachments(&mut self, target: Arc<Target>, files: Vec<FileChoice>) {
        let choices = Attachments {
            target,
            files: files.into_iter().map(Arc::new).collect(),
        };
        self.menu = Some(Menu::Files(choices, String::new(), None));
    }
}

impl Session {
    pub(super) fn file_press(&self, paper: &PickerRow, action: Action) -> Option<Press> {
        let library = self.known.library?;
        if !paper.is_reference() {
            return None;
        }
        let (pdf, others) = self.files.local.get(&paper.id).copied().unwrap_or_default();
        let zotero = self.files.zotero.contains(&paper.id.library);
        let supported = match action {
            Action::Zotero | Action::ZoteroPdf | Action::Highlights => zotero,
            Action::BibDesk(_) => self.files.bibdesk.contains(&paper.id.library),
            Action::Attachments => pdf || others || zotero,
            Action::CopyFile => self.copy_file && (pdf || zotero),
            Action::ShareFile => self.share_file && (pdf || zotero),
            _ => pdf || zotero,
        };
        supported.then(|| {
            Press::File(
                Arc::new(Target {
                    item: paper.id.clone(),
                    cite: paper.cite.clone(),
                    title: paper.title.clone(),
                    library,
                }),
                action,
            )
        })
    }

    pub(in crate::picker) fn show_reading(&mut self, target: Arc<Target>, file: Arc<FileChoice>, words: String) {
        let mut parts = vec![];
        let mut text = words.as_str();
        while !text.is_empty() {
            let end = text.char_indices().nth(3200).map_or(text.len(), |(i, _)| i);
            let split = if end == text.len() {
                end
            } else {
                text[..end].rfind(char::is_whitespace).filter(|&i| i > 0).unwrap_or(end)
            };
            parts.push(text[..split].to_owned());
            text = &text[split..];
        }
        self.reading = Some((file.label.clone(), parts));
        self.read_file = Some((target, file, 0));
    }
}
