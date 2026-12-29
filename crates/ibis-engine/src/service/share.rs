//! A pack of references to hand to someone (#1953): a reading
//! list in HTML, Markdown and plain text, BibTeX, RIS and Ibis's CSV template, and, only when asked, the
//! references' PDFs, zipped by default.
//!
//! Pack metadata is made from share-safe fields: the reading list by the CSL
//! formatter and the `.bib` by the BibTeX export, both through
//! `CitableFields`, which filters notes, annotations, private links and device
//! paths from the metadata. BibTeX keeps the person's valid citation keys.
//! PDFs come only from inside their library's folder or Zotero's folders,
//! unless the person allows files elsewhere on this computer, and are copied
//! as they are, opened under the PDF reader's rules (a plain local file,
//! never a link). One plan
//! serves the preview and the write, so both name the same files and sizes.
//! Nothing that exists is replaced, and no location appears in the answer.
use super::reading::Owner;
use super::*;
use crate::logbook::output;
use crate::request::ShareRequest;
use crate::write::{Proposals, WriteProblem};
use ibis_sources::pdf::{LocalPdf, PdfStamp};
use std::borrow::Cow;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

pub use ibis_core::contract::ability::PackFile;

/// The HTML reading list's place in the pack.
pub const READING_LIST: &str = "Reading list.html";
const MARKDOWN_LIST: &str = "Reading list.md";
pub(crate) const TEXT_LIST: &str = "Reading list.txt";
/// The BibTeX file's place in the pack.
pub const BIBTEX_FILE: &str = "References.bib";
const RIS_FILE: &str = "References.ris";
const SET_FILE: &str = "References.json";
const CSV_FILE: &str = "References.csv";
const SOURCES_FILE: &str = "Sources.csv";
const RIS_OMISSION: &str = "Not included in RIS.";
/// The folder the attached files go in.
pub const PDF_FOLDER: &str = "Attachments";

/// Details for the desktop review, drawn from the very same picks and
/// formatted list as the files. Omission indices refer to the original input,
/// not to the deduplicated or style-sorted list.
#[derive(Default)]
pub(crate) struct PackReview {
    pub expected: Option<(ibis_core::contract::Fingerprint, Vec<ItemRef>)>,
    pub preview: Vec<String>,
    pub sending: crate::abilities::sending::SendPlan,
    pub titles: Vec<String>,
    pub document: Option<PackedDocument>,
    pub previous: Option<Arc<PackedDocument>>,
    pub omitted: Vec<(&'static str, String)>,
    pub ris_dates_shortened: Vec<String>,
    pub withheld: Vec<(LossField, String)>,
    pub unresolved: Vec<String>,
    pub missing: Vec<String>,
    pub partial: Vec<String>,
    pub attachments: usize,
    pub text: Option<String>,
    pub html: Option<String>,
}

/// A desktop export can wait for approval after the scan has finished.
/// Keep only the identities of its inputs. Never rebuild it under an old approval.
pub(crate) struct PackedDocument {
    pub path: PathBuf,
    pub fingerprint: Fingerprint,
    pack: bool,
    records: Vec<(ItemRef, Fingerprint)>,
    unresolved: Vec<String>,
    files: Option<Vec<Attachments<Arc<ReviewedFile>>>>,
}

/// Record the bytes as they go into the staged pack. A later copy for an
/// service, or for another format, must carry those very bytes.
#[derive(PartialEq, Eq)]
struct ReviewedFile {
    stamp: PdfStamp,
    digest: OnceLock<[u8; 32]>,
}

fn review_files(
    found: &mut [Attachments<PackPdf>],
    previous: Option<&PackedDocument>,
) -> Vec<Attachments<Arc<ReviewedFile>>> {
    let mut prior = previous
        .and_then(|doc| doc.files.as_ref())
        .into_iter()
        .flatten()
        .flat_map(|row| &row.files);
    found
        .iter_mut()
        .map(|row| Attachments {
            expected: row.expected,
            files: row
                .files
                .iter_mut()
                .map(|file| {
                    let version = prior
                        .next()
                        .filter(|old| old.stamp == file.stamp)
                        .cloned()
                        .unwrap_or_else(|| {
                            Arc::new(ReviewedFile {
                                stamp: file.stamp,
                                digest: OnceLock::new(),
                            })
                        });
                    file.reviewed = Some(version.clone());
                    version
                })
                .collect(),
            missing: row.missing.clone(),
        })
        .collect()
}

impl PackedDocument {
    /// A single-file export uses the same library publication as the preview.
    /// Resolve the keys in the manuscript's scope, as the save check will.
    pub(crate) fn for_export(
        engine: &Engine,
        path: &Path,
        fingerprint: &Fingerprint,
        items: &[ItemRef],
        missing: usize,
        previous: Option<&Self>,
        cancel: &Cancellation,
    ) -> Result<Self, EngineError> {
        let mut unresolved = Vec::new();
        let scanned = engine.scan_for_share(path, cancel, Some(&mut unresolved), false)?;
        if scanned.fingerprint.as_ref() != Some(fingerprint)
            || scanned.found().iter().map(|found| &found.item).ne(items)
            || unresolved.len() != missing
        {
            return Err(error(ErrorCode::BadInput));
        }
        let snapshot = scanned.state.index.snapshot();
        let mut records = Vec::with_capacity(items.len());
        for item in items {
            let row = snapshot.get(item).ok_or(ErrorCode::NotFound)?;
            records.push((item.clone(), row.fingerprints.full.clone()));
        }
        let document = Self {
            path: path.to_owned(),
            fingerprint: fingerprint.clone(),
            pack: false,
            records,
            unresolved,
            files: None,
        };
        if previous.is_some_and(|old| !document.agrees(old)) {
            return Err(error(ErrorCode::BadInput));
        }
        Ok(document)
    }

    pub(crate) fn includes_files(&self) -> bool {
        self.files.is_some()
    }

    fn agrees(&self, previous: &Self) -> bool {
        self.fingerprint == previous.fingerprint
            && self.records == previous.records
            && self.unresolved == previous.unresolved
            && !matches!((&self.files, &previous.files), (Some(now), Some(then)) if now != then)
    }

    /// Compare in citation order, including newly resolved and newly ambiguous keys.
    pub(crate) fn matches(&self, engine: &Engine, cancel: &Cancellation) -> Result<bool, EngineError> {
        let mut unresolved = Vec::new();
        let scanned = engine.scan_for_share(&self.path, cancel, Some(&mut unresolved), self.pack)?;
        if unresolved != self.unresolved {
            return Ok(false);
        }
        let found = scanned.found();
        if scanned.fingerprint.as_ref() != Some(&self.fingerprint) || found.len() != self.records.len() {
            return Ok(false);
        }
        let snapshot = scanned.state.index.snapshot();
        let mut picks = Vec::new();
        for (i, (current, (id, version))) in found.iter().zip(&self.records).enumerate() {
            let Some(row) = snapshot.get(id) else { return Ok(false) };
            if &current.item != id || row.fingerprints.full != *version {
                return Ok(false);
            }
            if self.files.is_some() {
                picks.push((i, row.clone()));
            }
        }
        if let Some(files) = &self.files {
            let mut now = engine.pdfs(&scanned.state, &picks, true, cancel)?;
            if review_files(&mut now, Some(self)) != *files {
                return Ok(false);
            }
            for file in now.iter().flat_map(|row| &row.files) {
                copy_pdf(file, &mut std::io::sink(), cancel)?;
            }
        }
        Ok(true)
    }
}

/// The most bytes one pack holds, well within what any zip reader opens
/// without the 64-bit extensions.
pub const MAX_PACK_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// The most files one pack holds.
pub const MAX_PACK_FILES: usize = 10_000;
/// A file's name before its extension, in bytes: short enough for every system.
const MAX_NAME_BYTES: usize = 120;

/// What a pack holds, or would hold.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ShareResult {
    /// The pack was written; false when no destination was given.
    pub written: bool,
    /// Each file in the pack, by its place in it, with `/` between folders.
    pub files: Vec<PackFile>,
    /// The files' bytes together; a zip adds about a hundred bytes a file.
    pub total_bytes: u64,
    /// With a manuscript, the citation keys in first-citation order. The
    /// omission positions below refer to this list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub document_keys: Vec<String>,
    /// References the style could not write, so the reading list leaves them
    /// out: their zero-based places in `items`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_in_list: Vec<usize>,
    /// References without a usable citation key, which the `.bib` leaves out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_in_bibtex: Vec<usize>,
    /// References omitted from RIS: their zero-based places in items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_in_ris: Vec<usize>,
    /// References written to RIS with a shortened or omitted publication date: their zero-based places in items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ris_dates_shortened: Vec<usize>,
    /// References omitted from the CSL-JSON reference set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_in_set: Vec<usize>,
    /// References omitted from the CSV, which needs a type and a title.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_in_csv: Vec<usize>,
    /// Fields withheld from references, indexed by their original request positions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub losses: Vec<Loss>,
    /// With PDFs asked for, references none of whose PDFs could be added: it
    /// has none, or they are outside its library's folder, missing, linked,
    /// not on this computer or over 256 MiB.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without_pdf: Vec<usize>,
    /// Places of references with some of their attached files packed, and
    /// others left out: missing, outside the library's folders, or not
    /// plain local files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files_left_out: Vec<usize>,
}
impl ShareResult {
    /// Every reference is in every file it was asked for.
    pub fn complete(&self) -> bool {
        self.not_in_list.is_empty()
            && self.not_in_bibtex.is_empty()
            && self.not_in_ris.is_empty()
            && self.ris_dates_shortened.is_empty()
            && self.not_in_set.is_empty()
            && self.not_in_csv.is_empty()
            && self.losses.is_empty()
            && self.without_pdf.is_empty()
            && self.files_left_out.is_empty()
    }
}

pub(crate) enum Content {
    Bytes(Vec<u8>),
    Pdf(PackPdf),
}

/// Who a reference's files are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Ibis reads them: text, packs, Peek, Quick Look and AI apps. Only
    /// plain local files inside the library's folders, unless Settings allows
    /// files elsewhere.
    Read,
    /// The person opens or reveals them with the system, wherever they are.
    Open,
}

pub(crate) struct PackPdf {
    pub(crate) path: PathBuf,
    stamp: PdfStamp,
    reviewed: Option<Arc<ReviewedFile>>,
    /// The file's own extension, cleaned.
    extension: String,
    /// The library calls it a PDF, so it must open as one.
    pdf: bool,
}

/// One work's attachments, first located, then opened. Omitted names stay
/// in the local review. Neither the pack nor a command response contains them.
#[derive(Clone, Default, PartialEq, Eq)]
struct Attachments<T> {
    expected: usize,
    files: Vec<T>,
    missing: Vec<String>,
}

#[derive(Clone, Default)]
struct AttachedPath {
    path: PathBuf,
    pdf: bool,
    name: Option<String>,
}

/// Each file of a pack with its size.
pub(crate) fn sizes<'a>(files: impl Iterator<Item = &'a (String, Content)>) -> Vec<PackFile> {
    files
        .map(|(path, content)| PackFile {
            path: path.clone(),
            bytes: match content {
                Content::Bytes(bytes) => bytes.len() as u64,
                Content::Pdf(pdf) => pdf.stamp.bytes(),
            },
        })
        .collect()
}

impl Engine {
    /// The local PDF the person opens from a reference: its first, in the
    /// library's order, when it has several.
    pub(crate) fn reference_pdf(&self, item: &ItemRef, cancel: &Cancellation) -> Result<Option<String>, EngineError> {
        Ok(self.reference_pdfs(item, Reach::Open, cancel)?.into_iter().next())
    }

    /// A reference's local PDFs as `file:` links, for `reach`.
    pub(crate) fn reference_pdfs(
        &self,
        item: &ItemRef,
        reach: Reach,
        cancel: &Cancellation,
    ) -> Result<Vec<String>, EngineError> {
        Ok(self
            .reference_pdf_paths(item, reach, cancel)?
            .into_iter()
            .filter_map(|path| url::Url::from_file_path(path).ok().map(String::from))
            .collect())
    }

    /// Save a copy of the PDF the person opens from `item` at `destination`,
    /// a path they chose in a save dialog. `replace` says that a file was there
    /// and the dialog asked; without it no file is replaced. The copy is written
    /// beside it first, so a failed copy leaves any file there as it was.
    pub(crate) fn save_pdf_copy(
        &self,
        item: &ItemRef,
        destination: &Path,
        replace: bool,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        use ibis_sources::zotero_local::closed::{ClosedError, open_resident_file};
        let source = self
            .reference_pdf_paths(item, Reach::Open, cancel)?
            .into_iter()
            .next()
            .ok_or_else(|| error(ErrorCode::NotFound))?;
        let destination = if replace {
            replaceable_path(destination)?
        } else {
            destination_path(destination)?
        };
        let there = replace.then(|| seen(&destination)).flatten();
        let stopped = cancel.clone();
        let mut original = open_resident_file(&source, Arc::new(move || stopped.is_cancelled()))
            .map_err(|failure| match failure {
                ClosedError::CloudOnly => {
                    EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::OnlineOnlyFile)
                }
                ClosedError::Cancelled => error(ErrorCode::Cancelled),
                _ => error(ErrorCode::SourceUnavailable),
            })?
            .ok_or_else(|| error(ErrorCode::SourceUnavailable))?;
        // Compare both in the form used for opening attachments. On Windows
        // canonicalize alone would leave a verbatim prefix on just one side.
        if ibis_sources::openable_file(&destination).is_some_and(|existing| existing == source) {
            return Ok(());
        }
        let mut staged = ibis_os::atomic_file::AtomicFile::shared(&destination).map_err(|failure| written(&failure))?;
        cancel.check()?;
        std::io::copy(&mut original, staged.file_mut()).map_err(|failure| written(&failure))?;
        let stored = staged.stored().map_err(|failure| written(&failure))?;
        cancel.check()?;
        place_copy(&self.write_settings()?, "save-pdf", stored, &destination, there, || {
            !cancel.is_cancelled()
        })
    }

    /// A reference's local PDFs, for `reach`.
    pub(crate) fn reference_pdf_paths(
        &self,
        item: &ItemRef,
        reach: Reach,
        cancel: &Cancellation,
    ) -> Result<Vec<PathBuf>, EngineError> {
        Ok(match reach {
            Reach::Read => self
                .reference_pdf_files(item, cancel)?
                .into_iter()
                .map(|pdf| pdf.path)
                .collect(),
            Reach::Open => {
                let state = self.state()?;
                let pick = select(
                    state.index.snapshot(),
                    &state.libraries,
                    &ItemSelector::Id(item.clone()),
                )?;
                let mut paths: Vec<PathBuf> = Vec::new();
                for file in self
                    .attachment_paths(&state, &[(0, pick.clone())], false, true, cancel)?
                    .into_iter()
                    .flat_map(|found| found.files)
                {
                    cancel.check()?;
                    if let Some(path) = file.pdf.then(|| ibis_sources::openable_file(&file.path)).flatten()
                        && !paths.contains(&path)
                    {
                        paths.push(path);
                    }
                }
                paths
            }
        })
    }

    /// Whether a library file names a PDF for `item`, there or not.
    pub(crate) fn names_pdf(&self, item: &ItemRef) -> bool {
        let named = || {
            let state = self.state()?;
            let selector = ItemSelector::Id(item.clone());
            let pick = select(state.index.snapshot(), &state.libraries, &selector)?;
            if !matches!(self.owner(&state, pick)?, Owner::File(_)) {
                return Ok(false);
            }
            let files = self.listed(&state, &Owner::Snapshot, pick)?;
            Ok::<_, EngineError>(files.iter().any(|file| file.is_pdf() && !file.link_only))
        };
        named().unwrap_or(false)
    }

    pub(super) fn reference_pdf_files(
        &self,
        item: &ItemRef,
        cancel: &Cancellation,
    ) -> Result<Vec<PackPdf>, EngineError> {
        let state = self.state()?;
        let pick = select(
            state.index.snapshot(),
            &state.libraries,
            &ItemSelector::Id(item.clone()),
        )?;
        Ok(self
            .pdfs(&state, &[(0, pick.clone())], false, cancel)?
            .into_iter()
            .flat_map(|found| found.files)
            .collect())
    }

    /// Plan the pack for `request`, and write it when it names a destination.
    pub fn share(
        &self,
        request: &ShareRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ShareResult>, EngineError> {
        self.share_with_review(request, cancel, None)
    }

    pub(crate) fn share_with_review(
        &self,
        request: &ShareRequest,
        cancel: &Cancellation,
        mut review: Option<&mut PackReview>,
    ) -> Result<health::Checked<ShareResult>, EngineError> {
        cancel.check()?;
        if request.document.is_some() != request.items.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        let destination = request.destination.as_deref().map(destination_path).transpose()?;
        let (state, selectors, document_keys) = if let Some(document) = &request.document {
            let scanned = self.pack_manuscript(document, cancel, review.as_mut().map(|r| &mut r.unresolved))?;
            let found = scanned.found();
            if let Some((hash, items)) = review.as_ref().and_then(|review| review.expected.as_ref())
                && (scanned.fingerprint.as_ref() != Some(hash) || found.iter().map(|r| &r.item).ne(items))
            {
                return Err(EngineError::because(
                    ErrorCode::BadInput,
                    ErrorReason::DocumentCitations,
                ));
            }
            if let Some(review) = review.as_deref_mut() {
                review.document = Some(PackedDocument {
                    path: document.clone(),
                    pack: true,
                    fingerprint: scanned.fingerprint.clone().ok_or(ErrorCode::BadInput)?,
                    records: Vec::new(),
                    unresolved: review.unresolved.clone(),
                    files: None,
                });
            }
            let (keys, selectors): (_, Vec<_>) = found
                .into_iter()
                .map(|found| (found.current.clone(), ItemSelector::Id(found.item.clone())))
                .unzip();
            (scanned.state, Cow::Owned(selectors), keys)
        } else {
            (self.state()?, Cow::Borrowed(request.items.as_slice()), Vec::new())
        };
        ibis_core::citation::check_item_limit(selectors.len()).map_err(|_| error(ErrorCode::ResourceLimit))?;
        let snapshot = state.index.snapshot();
        // Each reference once, at the first place it was asked for.
        let mut picks: Vec<(usize, SnapshotObject)> = Vec::new();
        for (index, selector) in selectors.iter().enumerate() {
            let selected = select(snapshot, &state.libraries, selector)?;
            if !matches!(selected.object, LibraryObject::Record(_)) {
                return Err(error(ErrorCode::NotFound));
            }
            if !picks.iter().any(|(_, pick)| pick.object.id() == selected.object.id()) {
                picks.push((index, selected.clone()));
            }
        }
        let every_library = request.document.is_some()
            || selectors
                .iter()
                .any(|selector| matches!(selector, ItemSelector::Key(_)));
        let items: Vec<CitationItem> = picks
            .iter()
            .map(|(_, pick)| CitationItem {
                expected_cite: Some(pick.fingerprints.cite.clone()),
                ..CitationItem::new(pick.object.id().clone())
            })
            .collect();
        let health::Checked {
            value: listed,
            source_health,
        } = self.prepare_pack_in_state(
            &state,
            &CitationRequest {
                strict: false,
                items: items.clone(),
                keep_order: false,
                output: OutputSpec::Csl {
                    style: request
                        .style
                        .clone()
                        .unwrap_or_else(|| crate::outputs::DEFAULT_STYLE.into()),
                },
                form: CitationForm::BibliographyOnly,
                input_language: None,
                output_locale: request.output_locale.clone(),
            },
            every_library,
            cancel,
        )?;
        let kept = request
            .sources
            .then(|| self.online_settings.as_deref().map(crate::online::status::read))
            .map(Option::unwrap_or_default);
        let mut sources = ibis_core::csv::row(&SOURCE_COLUMNS);
        let mut dated = false;
        let mut csv = ibis_core::csv::header();
        let mut not_in_csv = Vec::new();
        let fields: Vec<CitableFields> = picks
            .iter()
            .map(|(index, pick)| {
                let mut map = serde_json::Map::new();
                if let LibraryObject::Record(record) = &pick.object {
                    map = record.csl.to_map();
                    if let Some(kept) = &kept {
                        dated |= date_access(&mut map, kept);
                    }
                }
                if request.reference_files {
                    match ibis_core::csv::record(&CitableFields::for_shared_csv(map.clone())) {
                        Some(row) => csv.push_str(&row),
                        None => not_in_csv.push(*index),
                    }
                }
                let fields = CitableFields::for_shared_file(map);
                if let (LibraryObject::Record(record), Some(kept)) = (&pick.object, &kept) {
                    sources.push_str(&source_row(record, fields.plain(), kept));
                }
                fields
            })
            .collect();
        let dialect = self.bib_dialect(
            request.dialect,
            request.document.as_deref(),
            None,
            picks.iter().map(|(_, pick)| &pick.object.id().library),
        );
        let records = |output: OutputSpec| match self.prepare_pack_in_state(
            &state,
            &CitationRequest {
                strict: false,
                items: items.clone(),
                keep_order: true,
                output,
                form: CitationForm::Normal,
                input_language: None,
                output_locale: None,
            },
            false,
            cancel,
        ) {
            Ok(records) => Ok(Some(records.value)),
            Err(failure) if failure.citation_error.is_some() => Ok(None),
            Err(failure) => Err(failure),
        };
        let reference_set = records(crate::outputs::resolve(&OutputSpec::Preset {
            name: "csl-json".into(),
        })?)?;
        let in_set = reference_set.as_ref().map(rendered).unwrap_or_default();
        let bibtex = records(dialect.output())?;
        let in_bibtex = bibtex.as_ref().map(rendered).unwrap_or_default();
        let bibtex = bibtex
            .map(|bibtex| {
                if !dated {
                    return bibtex.text;
                }
                // A source pack writes its entries again with the access dates it added.
                in_bibtex
                    .iter()
                    .filter_map(|&at| {
                        let LibraryObject::Record(record) = &picks[at].1.object else {
                            return None;
                        };
                        let key = record.citation_keys.first()?;
                        ibis_core::syntax::bib_entry(dialect, &key.value, &fields[at])
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n")
            })
            .filter(|text| !in_bibtex.is_empty() && !text.trim().is_empty())
            .map(|mut text| {
                if !text.ends_with('\n') {
                    text.push('\n');
                }
                text
            });
        let mut ris = String::new();
        let mut not_in_ris = Vec::new();
        let mut ris_dates_shortened = Vec::new();
        for (at, fields) in fields.iter().enumerate() {
            cancel.check()?;
            match ibis_core::ris::record(fields) {
                Ok(record) => {
                    ris.push_str(&record.text);
                    if record.date_shortened {
                        ris_dates_shortened.push(at);
                    }
                }
                Err(_) => not_in_ris.push(at),
            }
        }
        let mut found = if request.pdfs {
            self.pdfs(&state, &picks, true, cancel)?
        } else {
            Vec::new()
        };
        if let Some(review) = review.as_deref_mut()
            && let Some(document) = &mut review.document
        {
            document.records = picks
                .iter()
                .map(|(_, row)| (row.object.id().clone(), row.fingerprints.full.clone()))
                .collect();
            let previous = review.previous.as_deref().filter(|old| old.path == document.path);
            document.files = request.pdfs.then(|| review_files(&mut found, previous));
            if previous.is_some_and(|old| !document.agrees(old)) {
                return Err(EngineError::because(
                    ErrorCode::BadInput,
                    ErrorReason::DocumentCitations,
                ));
            }
        }
        let mut without_pdf = Vec::new();
        let mut files_left_out = Vec::new();
        let mut omitted_names = BTreeMap::new();
        for (attachments, (index, _)) in found.iter().zip(&picks) {
            if attachments.files.is_empty() {
                without_pdf.push(*index);
            } else if attachments.files.len() < attachments.expected {
                files_left_out.push(*index);
            }
            if review.is_some() && !attachments.missing.is_empty() {
                omitted_names.insert(*index, attachments.missing.join(", "));
            }
        }
        let found: Vec<_> = found.into_iter().map(|found| found.files).collect();
        let data = request.reference_files;
        let (bibtex, not_in_ris, ris_dates_shortened, not_in_csv) = if data {
            (bibtex, not_in_ris, ris_dates_shortened, not_in_csv)
        } else {
            (None, Vec::new(), Vec::new(), Vec::new())
        };
        let has = Holds {
            bibtex: bibtex.is_some(),
            ris: data && !ris.is_empty(),
            pdfs: found.iter().any(|files| !files.is_empty()),
        };
        let list = reading_list(&listed, &fields, has, &not_in_ris, request.numbered)?;
        let preview = list
            .plain
            .lines()
            .filter(|line| !line.trim().is_empty())
            .take(list.items.len().min(3))
            .map(str::to_owned)
            .collect();
        let pdf_files = attachment_names(found, &fields, request.numbered.then_some(list.items.as_slice()));
        let mut files = vec![
            (READING_LIST.to_owned(), Content::Bytes(list.html.into_bytes())),
            (MARKDOWN_LIST.to_owned(), Content::Bytes(list.markdown.into_bytes())),
            (TEXT_LIST.to_owned(), Content::Bytes(list.plain.into_bytes())),
        ];
        if let Some(text) = bibtex {
            files.push((BIBTEX_FILE.to_owned(), Content::Bytes(text.into_bytes())));
        }
        if data && !ris.is_empty() {
            files.push((RIS_FILE.to_owned(), Content::Bytes(ris.into_bytes())));
        }
        if let Some(set) = reference_set.filter(|_| data && !in_set.is_empty()) {
            files.push((SET_FILE.to_owned(), Content::Bytes(set.text.into_bytes())));
        }
        if data && not_in_csv.len() < picks.len() {
            files.push((CSV_FILE.to_owned(), Content::Bytes(csv.into_bytes())));
        }
        if kept.is_some() {
            files.push((SOURCES_FILE.to_owned(), Content::Bytes(sources.into_bytes())));
        }
        let attachments = pdf_files.len();
        files.extend(pdf_files);
        let place = |rendered: &[usize]| -> Vec<usize> {
            picks
                .iter()
                .enumerate()
                .filter(|(at, _)| !rendered.contains(at))
                .map(|(_, (index, _))| *index)
                .collect()
        };
        let packed = sizes(files.iter());
        let total_bytes = packed.iter().map(|file| file.bytes).sum();
        if total_bytes > MAX_PACK_BYTES || packed.len() > MAX_PACK_FILES {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let mut result = ShareResult {
            written: false,
            files: packed,
            total_bytes,
            document_keys,
            not_in_list: place(&list.items),
            not_in_bibtex: if data { place(&in_bibtex) } else { Vec::new() },
            not_in_ris: not_in_ris.iter().map(|&at| picks[at].0).collect(),
            ris_dates_shortened: ris_dates_shortened.iter().map(|&at| picks[at].0).collect(),
            not_in_set: if data { place(&in_set) } else { Vec::new() },
            not_in_csv,
            losses: picks
                .iter()
                .zip(&fields)
                .flat_map(|((index, _), fields)| fields.losses(*index))
                .collect(),
            without_pdf,
            files_left_out,
        };
        ensure_budget(&result)?;
        if let Some(destination) = &destination {
            cancel.check()?;
            if request.folder {
                write_folder(&self.write_settings()?, destination, &files, cancel)?;
            } else {
                write_zip(&self.write_settings()?, destination, &files, cancel)?;
            }
            result.written = true;
        }
        if let Some(review) = review {
            let titles: BTreeMap<_, _> = picks
                .iter()
                .zip(&fields)
                .map(|((index, pick), fields)| {
                    let title = fields
                        .plain()
                        .get("title")
                        .and_then(Value::as_str)
                        .map(ibis_core::model::strip_markup)
                        .filter(|text| !text.is_empty())
                        .unwrap_or_else(|| pick.object.id().key.clone());
                    (*index, title)
                })
                .collect();
            review.preview = preview;
            review.titles = list
                .items
                .iter()
                .map(|&at| picks[at].0)
                .chain(result.not_in_list.iter().copied())
                .map(|index| titles[&index].clone())
                .collect();
            for (name, indices) in [
                (READING_LIST, &result.not_in_list),
                (BIBTEX_FILE, &result.not_in_bibtex),
                (RIS_FILE, &result.not_in_ris),
                (SET_FILE, &result.not_in_set),
                (CSV_FILE, &result.not_in_csv),
            ] {
                review.omitted.extend(indices.iter().map(|i| (name, titles[i].clone())));
            }
            review.ris_dates_shortened = result.ris_dates_shortened.iter().map(|i| titles[i].clone()).collect();
            review.withheld = result
                .losses
                .iter()
                .filter_map(|loss| Some((loss.field, titles.get(&loss.item?)?.clone())))
                .collect();
            let label = |i: &usize| match omitted_names.get(i) {
                Some(names) => format!("{} ({names})", titles[i]),
                None => titles[i].clone(),
            };
            review.missing = result.without_pdf.iter().map(label).collect();
            review.partial = result.files_left_out.iter().map(label).collect();
            review.attachments = attachments;
            if !request.pdfs && !request.reference_files {
                for (name, content) in &files {
                    if let Content::Bytes(bytes) = content {
                        match name.as_str() {
                            TEXT_LIST => review.text = String::from_utf8(bytes.clone()).ok(),
                            READING_LIST => review.html = String::from_utf8(bytes.clone()).ok(),
                            _ => {}
                        }
                    }
                }
            }
            // A service flattens the pack or leaves attachments out, so none
            // has the local Attachments folder mentioned in the list footer.
            if has.pdfs {
                let remote = reading_list(
                    &listed,
                    &fields,
                    Holds { pdfs: false, ..has },
                    &not_in_ris,
                    request.numbered,
                )?;
                files[0].1 = Content::Bytes(remote.html.into_bytes());
                files[1].1 = Content::Bytes(remote.markdown.into_bytes());
            }
            review.sending.files = files;
            review.sending.links = fields.iter().flat_map(open_links).collect();
            // Only the reference files hold more of a note than the reading list shows.
            if data {
                let noted = picks.iter().filter_map(|(index, pick)| match &pick.object {
                    LibraryObject::Record(record) => Some((&titles[index], record.csl.to_map())),
                    _ => None,
                });
                review.sending.noted = noted.flat_map(|(title, csl)| from_note(title, &csl)).collect();
            }
        }
        Ok(health::Checked {
            source_health,
            value: result,
        })
    }

    /// For each pick, where its PDFs are and their sizes: only files its
    /// library keeps inside its folder or Zotero's storage, that open as
    /// local PDFs. With `any`, its attached files of every type. A library
    /// file is read once for all its picks.
    fn pdfs(
        &self,
        state: &State,
        picks: &[(usize, SnapshotObject)],
        any: bool,
        cancel: &Cancellation,
    ) -> Result<Vec<Attachments<PackPdf>>, EngineError> {
        let cancelled: Arc<dyn Fn() -> bool + Send + Sync> = {
            let cancel = cancel.clone();
            Arc::new(move || cancel.is_cancelled())
        };
        let found = self.attachment_paths(state, picks, any, self.outside_library(), cancel)?;
        let private = ibis_sources::identity::cache_dir().and_then(|root| root.join("pdf-words").canonicalize().ok());
        let mut sized = Vec::with_capacity(found.len());
        for Attachments {
            mut expected,
            files: paths,
            mut missing,
        } in found
        {
            let mut pdfs: Vec<PackPdf> = Vec::new();
            for AttachedPath { path, pdf, name } in paths {
                cancel.check()?;
                // Even an explicit outside-files grant excludes Ibis's own search text.
                if private
                    .as_ref()
                    .is_some_and(|dir| path.canonicalize().is_ok_and(|p| p.starts_with(dir)))
                {
                    continue;
                }
                // Two attachments naming one file pack it once.
                if pdfs.iter().any(|pdf| pdf.path == path) {
                    expected = expected.saturating_sub(1);
                    continue;
                }
                let opened = if pdf {
                    LocalPdf::open(&path, cancelled.clone())
                } else {
                    LocalPdf::open_any(&path, cancelled.clone())
                };
                if let Ok(file) = opened {
                    let extension = extension(&path);
                    pdfs.push(PackPdf {
                        path,
                        stamp: file.stamp(),
                        reviewed: None,
                        extension,
                        pdf,
                    });
                } else if !matches!(opened, Err(ibis_sources::pdf::Refusal::NotLocal))
                    && let Some(name) = name
                {
                    // A non-file can be the library folder itself. Keep its name private.
                    missing.push(name);
                }
            }
            sized.push(Attachments {
                expected,
                files: pdfs,
                missing,
            });
        }
        cancel.check()?;
        Ok(sized)
    }

    /// Where each pick's attachments are, as its library names them: the
    /// path and whether the library calls it a PDF; and how many
    /// files it names. `outside` allows paths beyond the library's folders.
    fn attachment_paths(
        &self,
        state: &State,
        picks: &[(usize, SnapshotObject)],
        any: bool,
        outside: bool,
        cancel: &Cancellation,
    ) -> Result<Vec<Attachments<AttachedPath>>, EngineError> {
        let mut found = vec![Attachments::default(); picks.len()];
        let mut by_file: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
        for (at, (_, pick)) in picks.iter().enumerate() {
            cancel.check()?;
            // A library Ibis cannot reach now simply gives no PDFs.
            let Ok(owner) = self.owner(state, pick) else { continue };
            match &owner {
                Owner::File(path) => by_file.entry(path.clone()).or_default().push(at),
                Owner::Zotero(reading, port, source) => {
                    let mut zotero = ibis_sources::zotero_source::LocalZotero::on_port(*port);
                    for attachment in self.listed(state, &owner, pick).unwrap_or_default() {
                        cancel.check()?;
                        if !(any || attachment.is_pdf()) || attachment.link_only {
                            continue;
                        }
                        found[at].expected += 1;
                        let name = attachment.file_name().map(str::to_owned);
                        if let Ok(Some(path)) = reading.file(&mut zotero, source, &attachment, outside) {
                            let pdf = attachment.is_pdf();
                            found[at].files.push(AttachedPath { path, pdf, name });
                        } else if let Some(name) = name {
                            found[at].missing.push(name);
                        }
                    }
                }
                Owner::Snapshot => {}
            }
        }
        for (library, members) in by_file {
            cancel.check()?;
            let parents: Vec<_> = members
                .iter()
                .map(|&at| &picks[at].1)
                .map(|row| (row.object.id(), &row.fingerprints.full))
                .collect();
            let wanted: HashSet<_> = parents.iter().map(|(item, _)| *item).collect();
            let mut names = BTreeMap::new();
            let named = |parent: &ItemRef, key: &str, name: &str| {
                if any && wanted.contains(parent) {
                    names.insert(key.to_owned(), name.to_owned());
                }
            };
            let located =
                ibis_sources::attachment_files_named(&library, &parents, outside, &|| cancel.is_cancelled(), named)
                    .map_err(|failure| match failure {
                        // The library changed since it was read: try again once it settles.
                        ibis_sources::SourceError::Changing => error(ErrorCode::NotFound),
                        failure => sources::source_error(failure),
                    })?;
            for (&at, attachments) in members.iter().zip(located) {
                let kept: Vec<(String, bool)> = self
                    .listed(state, &Owner::Snapshot, &picks[at].1)?
                    .into_iter()
                    .filter(|attachment| (any || attachment.is_pdf()) && !attachment.link_only)
                    .map(|attachment| {
                        let pdf = attachment.is_pdf();
                        (attachment.key, pdf)
                    })
                    .collect();
                found[at].expected = kept.len();
                for (key, file) in attachments {
                    if let Some(&(_, pdf)) = kept.iter().find(|(kept, _)| *kept == key)
                        && let Ok(Some(path)) = file
                    {
                        found[at].files.push(AttachedPath {
                            path,
                            pdf,
                            name: names.remove(&key),
                        });
                    }
                }
                found[at]
                    .missing
                    .extend(kept.iter().filter_map(|(key, _)| names.remove(key)));
            }
        }
        cancel.check()?;
        Ok(found)
    }
}

/// The places in the request of the items a result rendered.
const SOURCE_COLUMNS: [&str; 11] = [
    "key",
    "title",
    "DOI",
    "crossref",
    "crossref_checked",
    "URL",
    "link",
    "link_checked",
    "snapshot",
    "snapshot_date",
    "accessed",
];

fn day(seconds: u64) -> String {
    ibis_core::contract::utc_minute(seconds.saturating_mul(1000))[..10].to_owned()
}

/// Fill a missing `accessed` from the last check that found the link working.
/// Whether one was added.
fn date_access(map: &mut serde_json::Map<String, serde_json::Value>, kept: &crate::online::status::Status) -> bool {
    use crate::online::LinkStatus;
    let Some(url) = map.get("URL").and_then(serde_json::Value::as_str) else {
        return false;
    };
    if !map.contains_key("accessed")
        && let Some(entry) = recent_link(kept, url)
        && matches!(entry.status, Some(LinkStatus::Alive | LinkStatus::Redirected))
        && let Some(seconds) = entry.checked
    {
        let parts: Vec<u32> = day(seconds).split('-').filter_map(|part| part.parse().ok()).collect();
        map.insert("accessed".into(), serde_json::json!({"date-parts": [parts]}));
        return true;
    }
    false
}

/// The link a reading list opens for one reference, which may leave the scheme
/// out. The warning before a pack is sent reads the same one.
fn address(fields: &CitableFields) -> Option<Cow<'_, str>> {
    link(fields).map(|link| {
        if link.contains(':') {
            Cow::Borrowed(link)
        } else {
            Cow::Owned(format!("https://{link}"))
        }
    })
}

/// Every way `word` can be read as a link, in any spelling a reader or a
/// program would open: `HTTPS://`, inside brackets, or without a scheme.
fn links_in(word: &str) -> impl Iterator<Item = url::Url> {
    let word = word
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim_end_matches(['.', ',', ';', ')', ']', '}', '>', '"', '\'', '”', '’', '»']);
    let named = word.find("://").and_then(|at| {
        let scheme = word[..at]
            .rfind(|c: char| !c.is_ascii_alphanumeric())
            .map_or(0, |before| {
                before + word[before..].chars().next().map_or(1, char::len_utf8)
            });
        url::Url::parse(&word[scheme..]).ok()
    });
    // Without a scheme, the text before the first slash names the host.
    let host = word.split(['/', '?', '#']).next().unwrap_or_default();
    let address = host.contains('@') && (!host.contains(':') || host.starts_with("mailto:"));
    let bare = (host.contains('.') && !address)
        .then(|| url::Url::parse(&format!("https://{word}")).ok())
        .flatten();
    named.into_iter().chain(bare)
}

/// Each field a note fills, as `name: value (title)`.
fn from_note(title: &str, csl: &serde_json::Map<String, Value>) -> Vec<String> {
    fn say(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            Value::Array(values) => values.iter().map(say).collect::<Vec<_>>().join(" "),
            Value::Object(fields) => fields.values().map(say).collect::<Vec<_>>().join(" "),
            other => other.to_string(),
        }
    }
    let fields = CitableFields::shared_from_note(csl);
    let line = |(name, value): (&String, &Value)| format!("{name}: {} ({title})", say(value));
    fields.iter().map(line).collect()
}

/// The links in one record that carry a query, a fragment with a value or a
/// name, any of which can open a page that isn't public.
fn open_links(fields: &CitableFields) -> Vec<String> {
    fn texts<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
        match value {
            Value::String(text) => found.push(text),
            Value::Array(values) => values.iter().for_each(|value| texts(value, found)),
            Value::Object(fields) => fields.values().for_each(|value| texts(value, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    fields.plain().values().for_each(|value| texts(value, &mut found));
    let words = found.iter().flat_map(|text| text.split_whitespace()).flat_map(links_in);
    let listed = address(fields).and_then(|address| url::Url::parse(&address).ok());
    let mut links: Vec<String> = words.chain(listed).filter(opens_more).map(String::from).collect();
    links.sort();
    links.dedup();
    links
}

/// Whether what a link carries can open a page that isn't public.
fn opens_more(url: &url::Url) -> bool {
    url.has_host()
        && (url.query().is_some_and(|query| !query.is_empty())
            || url.fragment().is_some_and(|fragment| fragment.contains('='))
            || !url.username().is_empty()
            || url.password().is_some())
}

/// What a link check found, while it is recent enough to show.
fn recent_link<'a>(
    kept: &'a crate::online::status::Status,
    url: &str,
) -> Option<&'a crate::online::status::LinkRecord> {
    use crate::online::status::{LINK_TTL, fresh};
    crate::online::public_link(url)
        .and_then(|url| kept.links.get(&url))
        .filter(|entry| fresh(entry.checked, LINK_TTL) || entry.snapshot_url.is_some())
}

/// One reference's row of Sources.csv, from what the last online checks
/// found, with only the fields a shared file keeps.
fn source_row(
    record: &ibis_core::contract::Record,
    map: &serde_json::Map<String, serde_json::Value>,
    kept: &crate::online::status::Status,
) -> String {
    use crate::online::{LinkStatus, RetractionStatus};
    use serde_json::Value;
    let text = |value: Option<&Value>| value.and_then(Value::as_str).unwrap_or_default().to_owned();
    let doi = ibis_core::identifier::record_doi(record);
    let checked = doi
        .as_ref()
        .and_then(|doi| kept.dois.get(&doi.to_lowercase()))
        .filter(|entry| crate::online::status::fresh(entry.retraction_checked, crate::online::status::DOI_TTL));
    let crossref = checked.map_or_else(String::new, |entry| match entry.retraction {
        Some(RetractionStatus::UpdatesListed) => entry
            .updates
            .iter()
            .map(|update| {
                let id = crate::online::update_word(update.kind);
                crate::catalogue::text(id, None, &[]).unwrap_or_else(|| id.to_owned())
            })
            .collect::<Vec<_>>()
            .join("; "),
        Some(RetractionStatus::NoUpdatesListed) => "no updates".into(),
        Some(RetractionStatus::NoCrossrefRecord) => "no record".into(),
        _ => String::new(),
    });
    let url = text(map.get("URL"));
    let link = recent_link(kept, &url);
    let accessed = map
        .get("accessed")
        .and_then(|value| value.pointer("/date-parts/0"))
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(Value::as_u64)
                .map(|part| format!("{part:02}"))
                .collect::<Vec<_>>()
                .join("-")
        })
        .unwrap_or_default();
    // A snapshot stays; a link's status shows only while it is recent.
    let checked_link =
        link.filter(|entry| crate::online::status::fresh(entry.checked, crate::online::status::LINK_TTL));
    let link_status = checked_link
        .and_then(|entry| entry.status)
        .map_or("", |status| match status {
            LinkStatus::Alive => "working",
            LinkStatus::Redirected => "redirected",
            LinkStatus::Dead => "dead",
            LinkStatus::CouldNotCheck | LinkStatus::InvalidUrl => "",
        });
    ibis_core::csv::row(&[
        record
            .citation_keys
            .first()
            .map(|key| key.value.clone())
            .unwrap_or_default(),
        text(map.get("title")),
        doi.unwrap_or_default(),
        crossref,
        checked
            .and_then(|entry| entry.retraction_checked)
            .map(day)
            .unwrap_or_default(),
        url,
        link_status.to_owned(),
        checked_link
            .and_then(|entry| entry.checked)
            .map(day)
            .unwrap_or_default(),
        link.and_then(|entry| entry.snapshot_url.clone()).unwrap_or_default(),
        link.and_then(|entry| entry.snapshot_date.clone()).unwrap_or_default(),
        accessed,
    ])
}

fn rendered(result: &CitationResult) -> Vec<usize> {
    result
        .outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            ItemOutcome::Rendered { item } => Some(*item),
            _ => None,
        })
        .collect()
}

struct ReadingList {
    html: String,
    markdown: String,
    plain: String,
    items: Vec<usize>,
}

/// Each version of the reading list and the picks they list. They share
/// the formatter's display order and only link to checked DOIs and public URLs.
/// The files beside the reading list, so its closing note names only those.
#[derive(Clone, Copy)]
struct Holds {
    bibtex: bool,
    ris: bool,
    pdfs: bool,
}

// Pack content and the title submitted with it use the same language,
// even if the application language changes between review and confirmation.
pub(crate) fn pack_word(id: &str) -> String {
    crate::catalogue::text_in(ibis_core::contract::Language::English, id, None, &[]).unwrap_or_default()
}

fn reading_list(
    list: &CitationResult,
    fields: &[CitableFields],
    has: Holds,
    not_in_ris: &[usize],
    numbered: bool,
) -> Result<ReadingList, EngineError> {
    let mut order: Vec<usize> = Vec::new();
    let mut entries: BTreeMap<usize, Vec<&DisplayRun>> = BTreeMap::new();
    let listed = rendered(list);
    for node in &list.display.nodes {
        let Some(item) = node.item.filter(|item| listed.contains(item)) else {
            continue;
        };
        if !order.contains(&item) {
            order.push(item);
        }
        entries.entry(item).or_default().extend(&node.content);
    }
    if order.is_empty() {
        return Err(EngineError::citation(CitationError::UnsupportedForm));
    }
    let title = pack_word("app-share-page-title");
    let mut page = String::from("<!doctype html>\n<html");
    if let Some(language) = list
        .language
        .as_deref()
        .filter(|language| language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    {
        page.push_str(&format!(" lang=\"{language}\""));
    }
    page.push_str(">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>");
    escape(&mut page, &title);
    page.push_str("</title>\n<style>\n");
    page.push_str(PAGE_STYLE);
    page.push_str("</style>\n</head>\n<body>\n<main>\n<h1>");
    escape(&mut page, &title);
    page.push_str("</h1>\n<ol>\n");
    let mut markdown = String::from("# ");
    markdown_text(&mut markdown, &title);
    markdown.push_str("\n\n");
    let mut plain = String::new();
    let width = order.len().to_string().len().max(2);
    for (place, (item, runs)) in order.iter().map(|item| (item, &entries[item])).enumerate() {
        let mut entry = String::new();
        let mut text = String::new();
        for run in runs {
            run_html(&mut entry, run);
            text.push_str(&run.text);
        }
        let link = fields.get(*item).and_then(link);
        let address = fields.get(*item).and_then(address);
        let text = text.trim();
        // A style may write the same DOI its own way, bare or with other escapes.
        let doi = fields.get(*item).and_then(CitableFields::doi);
        let own = doi.and_then(|doi| doi_ending(text, doi.identifier()));
        let body = match (link, address.as_deref()) {
            _ if own.is_some() => {
                let body = own.map_or(text, |own| &text[..own.0]).trim_end();
                let bare = ["doi:", "DOI:"].into_iter().find_map(|label| body.strip_suffix(label));
                bare.unwrap_or(body).trim_end()
            }
            (Some(link), Some(address)) => [address, link]
                .into_iter()
                .find_map(|ending| {
                    text.strip_suffix(ending)
                        .or_else(|| text.strip_suffix('.')?.strip_suffix(ending))
                })
                .map_or(text, str::trim_end),
            _ => text,
        };
        if !plain.is_empty() {
            plain.push('\n');
        }
        let number = numbered.then(|| format!("{:0width$}", place + 1));
        if let Some(number) = &number {
            plain.push_str(number);
            plain.push(' ');
        }
        plain.push_str(body);
        match &number {
            Some(number) => {
                markdown.push_str(number);
                markdown.push_str(". ");
            }
            None => markdown.push_str("- "),
        }
        markdown_runs(&mut markdown, runs, body);
        if let (Some(link), Some(address)) = (link, address.as_deref()) {
            if !body.is_empty() {
                plain.push(' ');
            }
            plain.push_str(address);
            let mut shown = String::new();
            escape(&mut shown, own.map_or(link, |(start, end)| &text[start..end]));
            let mut href = String::new();
            escape(&mut href, address);
            let anchor = format!("<a href=\"{href}\">{shown}</a>");
            match entry.find(&shown) {
                Some(at) => entry.replace_range(at..at + shown.len(), &anchor),
                None => {
                    entry.push(' ');
                    entry.push_str(&anchor);
                }
            }
        }
        page.push_str("<li>");
        page.push_str(entry.trim());
        if not_in_ris.contains(item) {
            page.push_str(" <em>");
            escape(&mut page, RIS_OMISSION);
            page.push_str("</em>");
            markdown.push_str(" (");
            markdown_text(&mut markdown, RIS_OMISSION);
            markdown.push(')');
        }
        if let Some(address) = address.as_deref() {
            if !body.is_empty() || not_in_ris.contains(item) {
                markdown.push(' ');
            }
            markdown.push('[');
            markdown_text(&mut markdown, address);
            markdown.push_str("](<");
            escape(&mut markdown, address);
            markdown.push_str(">)");
        }
        plain.push('\n');
        markdown.push('\n');
        page.push_str("</li>\n");
    }
    page.push_str("</ol>\n");
    // Say only what the pack holds.
    let mut notes = Vec::new();
    if has.bibtex {
        notes.push(pack_word("app-share-page-import"));
    }
    if has.ris {
        notes.push(pack_word("app-share-page-ris"));
    }
    if has.pdfs {
        notes.push(pack_word("app-share-page-pdfs"));
    }
    if !notes.is_empty() {
        let notes = notes.join(" ");
        page.push_str("<p>");
        escape(&mut page, &notes);
        page.push_str("</p>\n");
        markdown.push('\n');
        markdown_text(&mut markdown, &notes);
        markdown.push('\n');
    }
    page.push_str("</main>\n</body>\n</html>\n");
    Ok(ReadingList {
        html: page,
        markdown,
        plain,
        items: order,
    })
}

/// `body`, the start of what the runs say, with their italics and bold.
pub(crate) fn markdown_runs(out: &mut String, runs: &[&DisplayRun], body: &str) {
    let mut parts: Vec<(&str, String)> = Vec::new();
    let mut left = body;
    for run in runs {
        let text = if left.len() == body.len() {
            run.text.trim_start()
        } else {
            &run.text
        };
        let (text, _) = text.split_at(text.len().min(left.len()));
        left = &left[text.len()..];
        let mark = match (run.italic, run.bold) {
            (true, true) => "***",
            (false, true) => "**",
            (true, false) => "*",
            (false, false) => "",
        };
        match parts.last_mut() {
            Some((last, joined)) if *last == mark => joined.push_str(text),
            _ => parts.push((mark, text.into())),
        }
    }
    for (mark, text) in parts {
        // A mark beside a space is an asterisk, not emphasis.
        let inner = text.trim();
        if mark.is_empty() || inner.is_empty() {
            markdown_text(out, &text);
            continue;
        }
        let start = text.len() - text.trim_start().len();
        out.push_str(&text[..start]);
        out.push_str(mark);
        markdown_text(out, inner);
        out.push_str(mark);
        out.push_str(&text[start + inner.len()..]);
    }
}

/// Keep metadata on one line and prevent it from becoming Markdown syntax.
pub(crate) fn markdown_text(out: &mut String, text: &str) {
    let mut leading_digits = true;
    for (index, character) in text.chars().filter(|c| !ibis_core::model::is_hidden(*c)).enumerate() {
        if "\\&*_[`]<>~!#$^@|+-".contains(character) || (leading_digits && index > 0 && matches!(character, '.' | ')'))
        {
            out.push('\\');
        }
        out.push(if character.is_control() { ' ' } else { character });
        leading_digits &= character.is_ascii_digit();
    }
}

const PAGE_STYLE: &str = ":root { color-scheme: light dark; }\n\
body { margin: 0; background: Canvas; color: CanvasText; font: 17px/1.55 Georgia, \"Times New Roman\", serif; }\n\
main { max-width: 44rem; margin: 0 auto; padding: 3rem 1rem; }\n\
h1 { font: 600 1.6rem/1.2 system-ui, sans-serif; margin: 0 0 2rem; }\n\
ol { list-style: none; margin: 0; padding: 0; }\n\
li { margin: 0 0 1rem; padding-left: 2rem; text-indent: -2rem; }\n\
a { color: LinkText; overflow-wrap: anywhere; }\n\
p { margin-top: 2.5rem; font: 0.9rem/1.45 system-ui, sans-serif; opacity: 0.75; }\n";

/// The reference's DOI link, or else its public address.
/// Where the text ends with this DOI, however it is written.
fn doi_ending(text: &str, doi: &str) -> Option<(usize, usize)> {
    let start = text
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(at, c)| at + c.len_utf8());
    let word = &text[start..];
    let same = |word: &str| {
        ibis_core::citable::DoiLink::new(&ibis_core::identifier::percent_decode(word))
            .is_some_and(|found| found.identifier().eq_ignore_ascii_case(doi))
    };
    [Some(word), word.strip_suffix('.')]
        .into_iter()
        .flatten()
        .find(|word| same(word))
        .map(|word| (start, start + word.len()))
}

fn link(fields: &CitableFields) -> Option<&str> {
    fields
        .doi()
        .map(ibis_core::citable::DoiLink::as_str)
        .or_else(|| fields.plain().get("URL").and_then(Value::as_str))
}

fn run_html(out: &mut String, run: &DisplayRun) {
    let mut tags: Vec<&str> = Vec::new();
    if run.italic {
        tags.push("i");
    }
    if run.bold {
        tags.push("b");
    }
    if run.underline {
        tags.push("u");
    }
    match run.script {
        Script::Superscript => tags.push("sup"),
        Script::Subscript => tags.push("sub"),
        Script::Normal => {}
    }
    for tag in &tags {
        out.push_str(&format!("<{tag}>"));
    }
    if run.small_caps {
        out.push_str("<span style=\"font-variant: small-caps\">");
    }
    escape(out, &run.text);
    if run.small_caps {
        out.push_str("</span>");
    }
    for tag in tags.iter().rev() {
        out.push_str(&format!("</{tag}>"));
    }
}

pub(crate) fn escape(out: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            character if ibis_core::model::is_hidden(character) => {}
            character => out.push(character),
        }
    }
}

/// A plain name for a copy of `record`'s file at `path`:
/// `Aster 2026 - Title.pdf`, keeping the file's own extension.
pub(crate) fn reference_file_name(record: &ibis_core::contract::Record, path: &Path) -> String {
    fields_file_name(&record.csl.to_map(), path)
}

/// [`reference_file_name`] of a reference no library has yet.
pub(crate) fn fields_file_name(fields: &serde_json::Map<String, serde_json::Value>, path: &Path) -> String {
    let stem = pdf_stem(&CitableFields::for_shared_file(fields.clone()));
    let stem = if stem.is_empty() { "Reference".to_owned() } else { stem };
    match extension(path).as_str() {
        "" => stem,
        extension => format!("{stem}.{extension}"),
    }
}

/// `Aster 2026 - Title`: the first author's or editor's family name, the
/// year and the title, as a name every system accepts.
fn pdf_stem(fields: &CitableFields) -> String {
    let person = ["author", "editor"].into_iter().find_map(|role| {
        let name = fields.names(role).first()?;
        name.family.clone().or_else(|| name.literal.clone())
    });
    let year = ibis_core::summary::issued_year(fields.plain().get("issued")).map(|year| year.to_string());
    let title = fields.plain().get("title").and_then(Value::as_str);
    let head = [person, year].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let stem = match (head.is_empty(), title) {
        (false, Some(title)) => format!("{head} - {title}"),
        (true, Some(title)) => title.to_owned(),
        (_, None) => head,
    };
    file_name(&stem)
}

/// `stem` cleaned for macOS, Windows and Linux alike: no separators, marks
/// Windows refuses, control or hidden characters, leading or trailing dots
/// and spaces, or reserved device names, and at most [`MAX_NAME_BYTES`].
fn file_name(stem: &str) -> String {
    let cleaned: String = stem
        .nfc()
        .filter(|character| !ibis_core::model::is_hidden(*character))
        .map(|character| {
            if character.is_control() || matches!(character, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                character
            }
        })
        .collect();
    let mut capped = String::new();
    for word in cleaned.split_whitespace() {
        let space = usize::from(!capped.is_empty());
        if capped.len() + space + word.len() > MAX_NAME_BYTES {
            if capped.is_empty() {
                for character in word.chars() {
                    if capped.len() + character.len_utf8() > MAX_NAME_BYTES {
                        break;
                    }
                    capped.push(character);
                }
            }
            break;
        }
        if space == 1 {
            capped.push(' ');
        }
        capped.push_str(word);
    }
    let trimmed = capped.trim_matches(|character: char| character == '.' || character.is_whitespace());
    let name = if trimmed.is_empty() { "Reference" } else { trimmed };
    if windows_device(name) {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

fn windows_device(name: &str) -> bool {
    let device = name.split('.').next().unwrap_or(name).trim_end().to_ascii_uppercase();
    matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].into_iter().any(|prefix| {
            device.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

/// Each pick's files under [`PDF_FOLDER`], named for their reference. With
/// `numbered`, the reading list's order, each name starts with its
/// reference's number there, and references the list leaves out follow.
fn attachment_names(
    found: Vec<Vec<PackPdf>>,
    fields: &[CitableFields],
    numbered: Option<&[usize]>,
) -> Vec<(String, Content)> {
    let mut order: Vec<usize> = numbered.map(<[usize]>::to_vec).unwrap_or_default();
    let rest: Vec<usize> = (0..found.len()).filter(|at| !order.contains(at)).collect();
    order.extend(rest);
    let width = order.len().to_string().len().max(2);
    let mut found: Vec<Option<Vec<PackPdf>>> = found.into_iter().map(Some).collect();
    let mut taken = HashSet::new();
    let mut named = Vec::new();
    for (place, &at) in order.iter().enumerate() {
        let Some(files) = found.get_mut(at).and_then(Option::take) else {
            continue;
        };
        let stem = pdf_stem(&fields[at]);
        let stem = match numbered {
            Some(_) => format!("{:0width$} {stem}", place + 1),
            None => stem,
        };
        for file in files {
            let name = unique(&stem, &file.extension, &mut taken);
            named.push((format!("{PDF_FOLDER}/{name}"), Content::Pdf(file)));
        }
    }
    named
}

/// The file's extension, lowercase, if it is a short plain one; else none.
pub(super) fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|extension| extension.to_str())
        .filter(|extension| (1..=8).contains(&extension.len()) && extension.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}

/// `stem.ext`, or `stem (2).ext` and on when a name already in the pack is
/// the same to a system that ignores case or composition.
fn unique(stem: &str, extension: &str, taken: &mut HashSet<String>) -> String {
    let dot = if extension.is_empty() { "" } else { "." };
    let mut number = 1;
    loop {
        let name = if number == 1 {
            format!("{stem}{dot}{extension}")
        } else {
            format!("{stem} ({number}){dot}{extension}")
        };
        if taken.insert(name.chars().flat_map(char::to_uppercase).nfc().collect()) {
            return name;
        }
        number += 1;
    }
}

pub(crate) fn written(failure: &std::io::Error) -> EngineError {
    EngineError::because(
        ErrorCode::BadInput,
        if failure.kind() == std::io::ErrorKind::AlreadyExists {
            ErrorReason::DestinationExists
        } else {
            ErrorReason::DestinationUnwritable
        },
    )
}

pub(crate) fn destination_path(path: &Path) -> Result<PathBuf, EngineError> {
    let path = chosen_path(path)?;
    if path.symlink_metadata().is_ok() {
        return Err(EngineError::because(
            ErrorCode::BadInput,
            ErrorReason::DestinationExists,
        ));
    }
    Ok(path)
}

/// [`destination_path`] where a file may already be: the person chose to
/// replace it. A link or folder there is still refused.
pub(crate) fn replaceable_path(path: &Path) -> Result<PathBuf, EngineError> {
    let path = chosen_path(path)?;
    match path.symlink_metadata() {
        Ok(found) if !found.is_file() => Err(EngineError::because(
            ErrorCode::BadInput,
            ErrorReason::DestinationExists,
        )),
        _ => Ok(path),
    }
}

/// What tells the file at `path` from one saved there later; none when the
/// name is free.
#[derive(PartialEq)]
pub(crate) struct SeenFile(u64, Option<std::time::SystemTime>, Fingerprint);

pub(crate) fn seen(path: &Path) -> Option<SeenFile> {
    let found = path.symlink_metadata().ok().filter(|m| m.is_file())?;
    let file = std::fs::File::open(path).ok()?;
    Some(SeenFile(
        found.len(),
        found.modified().ok(),
        Fingerprint::of_reader(file, &|| false).ok()?,
    ))
}

/// Publish the staged copy while the file and the person's choice still stand.
pub(crate) fn place_copy(
    settings: &Path,
    action: &str,
    stored: ibis_os::atomic_file::StoredFile,
    path: &Path,
    there: Option<SeenFile>,
    live: impl Fn() -> bool,
) -> Result<(), EngineError> {
    let failed = |error: crate::write::WriteError| {
        if error.kind() == WriteProblem::Cancelled {
            return ErrorCode::Cancelled.into();
        }
        let reason = match error.kind() {
            WriteProblem::Changed if there.is_some() => ErrorReason::DestinationChanged,
            WriteProblem::Changed => ErrorReason::DestinationExists,
            _ => ErrorReason::DestinationUnwritable,
        };
        EngineError::because(ErrorCode::BadInput, reason)
    };
    let files = Proposals::beside(settings).lock().map_err(failed)?;
    let before = there.as_ref().map(|old| old.2.clone());
    let step = output::stored(path, before.clone(), stored).map_err(failed)?;
    let check = || {
        if !live() {
            return Err(WriteProblem::Cancelled.into());
        }
        if there.is_some() && seen(path) != there {
            return Err(WriteProblem::Changed.into());
        }
        Ok(())
    };
    if Some(&step.mark) == before.as_ref() {
        return check().map_err(failed);
    }
    output::save(&files, action, vec![step], &[], &check).map_err(failed)
}

/// An absolute path a save dialog gave, in its real folder.
fn chosen_path(path: &Path) -> Result<PathBuf, EngineError> {
    let invalid = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable);
    let name = path.file_name().ok_or_else(invalid)?;
    if !path.is_absolute() {
        return Err(invalid());
    }
    #[cfg(windows)]
    if !windows_file_path(path) {
        return Err(invalid());
    }
    let parent = path.parent().ok_or_else(invalid)?;
    let parent = parent.canonicalize().map_err(|failure| written(&failure))?;
    Ok(parent.join(name))
}

#[cfg(windows)]
fn windows_file_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
        Prefix::UNC(_, share) | Prefix::VerbatimUNC(_, share)
            if !["pipe", "mailslot"].iter().any(|name| share.eq_ignore_ascii_case(name)) => {}
        _ => return false,
    }
    components.all(|component| {
        if let Component::Normal(name) = component {
            let name = name.to_string_lossy();
            !windows_device(&name)
                && !name.ends_with(['.', ' '])
                && !name
                    .chars()
                    .any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        } else {
            true
        }
    })
}

fn destination_error(destination: &Path, failure: &std::io::Error) -> EngineError {
    // Windows can deny publication when the existing destination is a directory.
    if failure.kind() == std::io::ErrorKind::PermissionDenied && destination.symlink_metadata().is_ok() {
        return EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationExists);
    }
    written(failure)
}

/// Copy a planned file, refused if it is no longer the file the plan opened.
fn copy_pdf(planned: &PackPdf, out: &mut impl Write, cancel: &Cancellation) -> Result<(), EngineError> {
    let changed = || error(ErrorCode::SourceUnavailable);
    let cancelled: Arc<dyn Fn() -> bool + Send + Sync> = {
        let cancel = cancel.clone();
        Arc::new(move || cancel.is_cancelled())
    };
    let pdf = if planned.pdf {
        LocalPdf::open(&planned.path, cancelled)
    } else {
        LocalPdf::open_any(&planned.path, cancelled)
    }
    .map_err(|_| changed())?;
    if pdf.stamp() != planned.stamp {
        return Err(changed());
    }
    let Some(reviewed) = &planned.reviewed else {
        pdf.copy_to(out).map_err(|_| changed())?;
        return Ok(());
    };
    use sha2::{Digest, Sha256};
    struct Copy<'a, W> {
        out: &'a mut W,
        hash: Sha256,
        cancel: &'a Cancellation,
    }
    impl<W: Write> Write for Copy<'_, W> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.cancel.is_cancelled() {
                return Err(std::io::Error::other("cancelled"));
            }
            let n = self.out.write(bytes)?;
            self.hash.update(&bytes[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.out.flush()
        }
    }
    let mut copy = Copy {
        out,
        hash: Sha256::new(),
        cancel,
    };
    pdf.copy_to(&mut copy).map_err(|_| changed())?;
    let actual: [u8; 32] = copy.hash.finalize().into();
    if reviewed.digest.get_or_init(|| actual) != &actual {
        return Err(EngineError::because(
            ErrorCode::BadInput,
            ErrorReason::DocumentCitations,
        ));
    }
    Ok(())
}

/// Publish only a finished pack, taking its name without replacing anything.
fn write_zip(
    settings: &Path,
    destination: &Path,
    files: &[(String, Content)],
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    let mut staged = ibis_os::atomic_file::AtomicFile::shared(destination)
        .map_err(|failure| destination_error(destination, &failure))?;
    let unwritable = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable);
    let mut zip = zip::ZipWriter::new(staged.file_mut());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    for (name, content) in files {
        cancel.check()?;
        zip.start_file(name.as_str(), options).map_err(|_| unwritable())?;
        write_content(content, &mut zip, cancel)?;
    }
    let _ = zip.finish().map_err(|_| unwritable())?;
    let stored = staged.stored().map_err(|failure| written(&failure))?;
    cancel.check()?;
    place_copy(settings, "export-pack", stored, destination, None, || {
        !cancel.is_cancelled()
    })
}

fn write_folder(
    settings: &Path,
    destination: &Path,
    files: &[(String, Content)],
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    let staged = ibis_os::atomic_file::StagedDir::new(destination).map_err(|failure| written(&failure))?;
    let pdfs = staged.path().join(PDF_FOLDER);
    if files.iter().any(|(_, content)| matches!(content, Content::Pdf(_))) {
        std::fs::create_dir(&pdfs).map_err(|failure| written(&failure))?;
    }
    for (name, content) in files {
        cancel.check()?;
        let mut file = std::fs::File::create_new(staged.path().join(name)).map_err(|failure| written(&failure))?;
        write_content(content, &mut file, cancel)?;
        file.sync_all().map_err(|failure| written(&failure))?;
    }
    cancel.check()?;
    let names = files.iter().map(|(name, _)| name.as_str()).collect();
    let step = output::folder(destination, staged, names)?;
    let store = Proposals::beside(settings).lock()?;
    output::save(&store, "export-folder", vec![step], &[], &|| {
        cancel.check().map_err(|_| WriteProblem::Cancelled.into())
    })?;
    Ok(())
}

pub(crate) fn write_content(content: &Content, out: &mut impl Write, cancel: &Cancellation) -> Result<(), EngineError> {
    match content {
        Content::Bytes(bytes) => out.write_all(bytes).map_err(|failure| written(&failure)),
        Content::Pdf(pdf) => copy_pdf(pdf, out, cancel),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_that_ends_with_its_doi_shows_where_in_any_spelling() {
        for (text, ends) in [
            ("Reed. https://doi.org/10.5555/x(1)%3C2%3EZ.", true),
            ("Reed, doi: 10.5555/X(1)<2>z.", true),
            ("Reed.\u{a0}https://doi.org/10.5555/x%281%29%3C2%3EZ", true),
            ("Reed. https://doi.org/10.5555/x(1)%3C2%3EZ, read today.", false),
            ("Reed. https://doi.org/10.5555/x", false),
            ("", false),
        ] {
            assert_eq!(doi_ending(text, "10.5555/x(1)<2>Z").is_some(), ends, "{text}");
        }
    }

    #[test]
    fn every_spelling_of_a_link_that_can_open_a_private_page_is_named() {
        for (text, named) in [
            (
                "https://example.org/paper?key=abc",
                Some("https://example.org/paper?key=abc"),
            ),
            (
                "HTTPS://example.org/paper?key=abc",
                Some("https://example.org/paper?key=abc"),
            ),
            ("example.org/paper?key=abc", Some("https://example.org/paper?key=abc")),
            ("//example.org/paper?key=abc", Some("https://example.org/paper?key=abc")),
            ("www.example.org#token=abc", Some("https://www.example.org/#token=abc")),
            (
                "See (HtTp://example.org/a?key=abc).",
                Some("http://example.org/a?key=abc"),
            ),
            (
                "Read at:https://example.org/a?key=abc, today",
                Some("https://example.org/a?key=abc"),
            ),
            (
                "example.org/a?to=https://b.org/",
                Some("https://example.org/a?to=https://b.org/"),
            ),
            ("ftp://fen:abc@example.org/a", Some("ftp://fen:abc@example.org/a")),
            ("fen:abc@example.org/a", Some("https://fen:abc@example.org/a")),
            ("https://example.org/paper", None),
            ("example.org/paper", None),
            ("doi:10.5555/x", None),
            ("fen@example.org", None),
            ("mailto:fen@example.org", None),
            ("Who cites whom? Lanterns, e.g. at sea.", None),
        ] {
            let links = text.split_whitespace().flat_map(links_in).filter(opens_more);
            let links: Vec<_> = links.map(String::from).collect();
            assert_eq!(links, named.into_iter().collect::<Vec<_>>(), "{text}");
        }
    }

    #[test]
    fn packs_publish_once_on_a_writable_disk() {
        let folder = crate::test_support::scratch().unwrap();
        let cancel = Cancellation::default();
        let files = [("refs.bib".to_owned(), Content::Bytes(b"invented".to_vec()))];
        let dir = folder.path().join("two books");
        let zip = folder.path().join("書.zip");
        let packed = write_zip(&folder.path().join("settings.json"), &zip, &files, &cancel);
        let unpacked = write_folder(&folder.path().join("settings.json"), &dir, &files, &cancel);
        assert!(packed.is_ok() && unpacked.is_ok(), "{packed:?} {unpacked:?}");
        assert!(write_zip(&folder.path().join("settings.json"), &zip, &[], &cancel).is_err());
        assert!(write_folder(&folder.path().join("settings.json"), &dir, &[], &cancel).is_err());
        assert_eq!(std::fs::read(dir.join("refs.bib")).unwrap(), b"invented");
        assert_eq!(
            zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap().len(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn packs_and_saved_pdf_copies_use_ordinary_permissions_and_keep_replaced_ones() {
        use std::os::unix::fs::PermissionsExt;

        let folder = crate::test_support::scratch().unwrap();
        let cancel = Cancellation::default();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;

        let plain_file = folder.path().join("ordinary.txt");
        std::fs::write(&plain_file, b"ordinary").unwrap();
        let plain_dir = folder.path().join("ordinary-dir");
        std::fs::create_dir(&plain_dir).unwrap();

        let files = [("refs.bib".to_owned(), Content::Bytes(b"invented".to_vec()))];
        let zip = folder.path().join("pack.zip");
        let dir = folder.path().join("pack");
        write_zip(&folder.path().join("settings.json"), &zip, &files, &cancel).unwrap();
        write_folder(&folder.path().join("settings.json"), &dir, &files, &cancel).unwrap();
        assert_eq!(mode(&zip), mode(&plain_file));
        assert_eq!(mode(&dir), mode(&plain_dir));

        let library_dir = folder.path().join("library");
        std::fs::create_dir_all(library_dir.join("papers")).unwrap();
        std::fs::write(library_dir.join("papers/aster.pdf"), b"%PDF-1.4\n%%EOF\n").unwrap();
        let bib = library_dir.join("refs.bib");
        std::fs::write(
            &bib,
            "@book{aster2026, title={Invented}, file={:papers/aster.pdf:PDF}}\n",
        )
        .unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(folder.path().join("settings.json"));
        engine.open_file(&bib, &cancel).unwrap();
        let state = engine.state().unwrap();
        let item = select(
            state.index.snapshot(),
            &state.libraries,
            &ItemSelector::Key("aster2026".into()),
        )
        .unwrap()
        .object
        .id()
        .clone();

        let copy = folder.path().join("saved.pdf");
        engine.save_pdf_copy(&item, &copy, false, &cancel).unwrap();
        assert_eq!(mode(&copy), mode(&plain_file));

        std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o640)).unwrap();
        engine.save_pdf_copy(&item, &copy, true, &cancel).unwrap();
        assert_eq!(mode(&copy), 0o640);
    }

    #[cfg(windows)]
    #[test]
    fn destinations_are_windows_files_and_folders() {
        assert!(windows_file_path(Path::new(r"C:\Export\pack.zip")));
        assert!(windows_file_path(Path::new(r"\\?\C:\Export\pack")));
        assert!(!windows_file_path(Path::new(r"C:\Export\pack.zip:stream")));
        assert!(!windows_file_path(Path::new(r"C:\Export\COM¹.draft.pdf")));
        assert!(!windows_file_path(Path::new(r"\\.\C:\Export\pack.zip")));
    }

    #[test]
    fn names_suit_every_system_and_never_collide() {
        assert_eq!(
            file_name("Aster 2026 - Lanterns: a/b\\c?"),
            "Aster 2026 - Lanterns a b c"
        );
        assert_eq!(file_name("  ..CON  "), "_CON");
        assert_eq!(file_name("com1.draft"), "_com1.draft");
        assert_eq!(file_name("LPT².draft"), "_LPT².draft");
        assert_eq!(file_name("Console"), "Console");
        // A direction override could disguise `fdp.exe` as `exe.pdf`.
        assert_eq!(file_name("\u{202e}..."), "Reference");
        assert_eq!(file_name("Aster\u{202e}fdp.exe"), "Asterfdp.exe");
        let long = file_name(&"é".repeat(400));
        assert!(long.len() <= MAX_NAME_BYTES && long.chars().all(|c| c == 'é'));
        let mut taken = HashSet::new();
        // Composed and decomposed, upper and lower case are one name on macOS and Windows.
        assert_eq!(unique("Café", "pdf", &mut taken), "Café.pdf");
        assert_eq!(unique("cafe\u{301}", "pdf", &mut taken), "cafe\u{301} (2).pdf");
        assert_eq!(unique("CAFÉ", "pdf", &mut taken), "CAFÉ (3).pdf");
        assert_eq!(unique("Σ", "pdf", &mut taken), "Σ.pdf");
        assert_eq!(unique("ς", "pdf", &mut taken), "ς (2).pdf");
        // Another type keeps its own extension, and one without stays bare.
        assert_eq!(unique("Café", "epub", &mut taken), "Café.epub");
        assert_eq!(unique("Café", "", &mut taken), "Café");
        assert_eq!(unique("Café", "", &mut taken), "Café (2)");
    }

    #[test]
    fn an_attached_files_extension_is_kept_only_when_plain() {
        assert_eq!(extension(Path::new("/invented/Notes.DOCX")), "docx");
        assert_eq!(extension(Path::new("/invented/data.tar.gz")), "gz");
        assert_eq!(extension(Path::new("/invented/README")), "");
        assert_eq!(extension(Path::new("/invented/x.\u{202e}fdp")), "");
        assert_eq!(extension(Path::new("/invented/x.averyverylongone")), "");
    }

    #[cfg(unix)]
    #[test]
    fn the_person_opens_a_pdf_anywhere_while_reading_keeps_to_the_library() {
        let directory = tempfile::tempdir().unwrap();
        let elsewhere = directory.path().join("elsewhere");
        let library = directory.path().join("library");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(&library).unwrap();
        std::fs::write(elsewhere.join("outside.pdf"), "%PDF-1.7\n").unwrap();
        std::fs::write(elsewhere.join("tool.sh"), "#!/bin/sh\n").unwrap();
        // A link inside the library to the outside file, and a field calling a script a PDF.
        std::os::unix::fs::symlink(elsewhere.join("outside.pdf"), library.join("linked.pdf")).unwrap();
        let path = library.join("invented.bib");
        std::fs::write(
            &path,
            format!(
                "@book{{far,title={{Far}},file={{:{}:PDF}}}}\n\
                 @book{{linked,title={{Linked}},file={{:linked.pdf:PDF}}}}\n\
                 @book{{tool,title={{Tool}},file={{:{}:PDF}}}}\n",
                elsewhere.join("outside.pdf").display(),
                elsewhere.join("tool.sh").display()
            ),
        )
        .unwrap();
        let engine = Engine::new().unwrap();
        engine
            .dispatch(
                crate::Method::Libraries,
                &serde_json::json!({"action":"open-file","path":path}),
                &Cancellation::default(),
            )
            .unwrap();
        let item = |key: &str| {
            let state = engine.state().unwrap();
            select(state.index.snapshot(), &state.libraries, &ItemSelector::Key(key.into()))
                .unwrap()
                .object
                .id()
                .clone()
        };
        let cancel = Cancellation::default();
        let target = url::Url::from_file_path(std::fs::canonicalize(elsewhere.join("outside.pdf")).unwrap())
            .unwrap()
            .to_string();
        for key in ["far", "linked"] {
            assert_eq!(
                engine.reference_pdfs(&item(key), Reach::Open, &cancel).unwrap(),
                std::slice::from_ref(&target)
            );
            assert!(
                engine
                    .reference_pdfs(&item(key), Reach::Read, &cancel)
                    .unwrap()
                    .is_empty()
            );
        }
        assert!(
            engine
                .reference_pdfs(&item("tool"), Reach::Open, &cancel)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_saved_copy_takes_a_plain_name_and_replaces_only_what_the_person_chose() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("x1.pdf"), "%PDF-1.7\ninvented\n").unwrap();
        let path = directory.path().join("invented.bib");
        std::fs::write(
            &path,
            "@book{lee,author={Lee, Ada},title={An Invented: Atlas},year={2026},file={:x1.pdf:PDF}}\n",
        )
        .unwrap();
        let engine = Engine::new()
            .unwrap()
            .with_online_settings(directory.path().join("settings.json"));
        engine
            .dispatch(
                crate::Method::Libraries,
                &serde_json::json!({"action":"open-file","path":path}),
                &Cancellation::default(),
            )
            .unwrap();
        let state = engine.state().unwrap();
        let pick = select(
            state.index.snapshot(),
            &state.libraries,
            &ItemSelector::Key("lee".into()),
        )
        .unwrap();
        let LibraryObject::Record(record) = &pick.object else {
            panic!("a record")
        };
        assert_eq!(
            reference_file_name(record, Path::new("/invented/x1.PDF")),
            "Lee 2026 - An Invented Atlas.pdf"
        );
        let item = pick.object.id().clone();
        let copies = directory.path().join("copies");
        std::fs::create_dir(&copies).unwrap();
        let copy = copies.join("Lee 2026 - An Invented Atlas.pdf");
        std::fs::write(&copy, "older").unwrap();
        // It came after the save dialog closed, which so never asked about it.
        let failure = engine
            .save_pdf_copy(&item, &copy, false, &Cancellation::default())
            .unwrap_err();
        assert_eq!(failure.reason, Some(ErrorReason::DestinationExists));
        assert_eq!(std::fs::read(&copy).unwrap(), b"older");
        engine
            .save_pdf_copy(&item, &copy, true, &Cancellation::default())
            .unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"%PDF-1.7\ninvented\n");
        // Saving over the PDF itself changes nothing.
        let source = directory.path().join("x1.pdf");
        std::fs::File::options()
            .write(true)
            .open(&source)
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH)
            .unwrap();
        let before = std::fs::metadata(&source).unwrap().modified().unwrap();
        engine
            .save_pdf_copy(&item, &source, true, &Cancellation::default())
            .unwrap();
        assert_eq!(std::fs::metadata(&source).unwrap().modified().unwrap(), before);
        assert_eq!(std::fs::read(&source).unwrap(), b"%PDF-1.7\ninvented\n");
        assert_eq!(std::fs::read_dir(&copies).unwrap().count(), 1);
    }

    #[test]
    fn a_saved_copy_never_takes_the_place_of_a_file_that_came_since() {
        let folder = crate::test_support::scratch().unwrap();
        let path = folder.path().join("Atlas.pdf");
        let copy = || {
            let staged = ibis_os::atomic_file::AtomicFile::export(&path, b"copy").unwrap();
            staged.stored().unwrap()
        };
        let publish = |stored, there| {
            place_copy(
                &folder.path().join("settings.json"),
                "save-pdf",
                stored,
                &path,
                there,
                || true,
            )
        };
        let reason = |result: Result<(), EngineError>| result.unwrap_err().reason;
        // The name was free when the copy began.
        let (free, stored) = (seen(&path), copy());
        std::fs::write(&path, "theirs").unwrap();
        assert_eq!(reason(publish(stored, free)), Some(ErrorReason::DestinationExists));
        assert_eq!(std::fs::read(&path).unwrap(), b"theirs");
        // The person chose to replace a file, and another one is there now.
        let (chosen, stored) = (seen(&path), copy());
        std::fs::write(&path, "another").unwrap();
        assert_eq!(reason(publish(stored, chosen)), Some(ErrorReason::DestinationChanged));
        assert_eq!(std::fs::read(&path).unwrap(), b"another");
        publish(copy(), seen(&path)).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"copy");
    }

    #[test]
    fn jabref_and_mendeley_search_results_open_the_linked_pdf() {
        for (bib, query, pdf) in [
            (
                include_str!("../../../../fixtures/bibtex/jabref.bib"),
                r#"in:"Estuary maps""#,
                "Tidal clocks.pdf",
            ),
            (
                include_str!("../../../../fixtures/bibtex/mendeley.bib"),
                "harbour",
                "Harbour lights.pdf",
            ),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let papers = directory.path().join("papers");
            std::fs::create_dir(&papers).unwrap();
            let target = papers.join(pdf);
            std::fs::write(&target, "%PDF-1.7\ninvented\n").unwrap();
            let path = directory.path().join("library.bib");
            std::fs::write(&path, bib).unwrap();
            let engine = Engine::new().unwrap().without_file_watches();
            let cancel = Cancellation::default();
            engine
                .dispatch(
                    crate::Method::Libraries,
                    &serde_json::json!({"action":"open-file","path":path}),
                    &cancel,
                )
                .unwrap();
            let request = serde_json::from_value(serde_json::json!({"query":query})).unwrap();
            let results = engine.search(&request, &cancel).unwrap();
            assert_eq!(results.hits.len(), 1, "{query}");
            let item = results.hits[0].item.object.id();
            let opened = engine.reference_pdf(item, &cancel).unwrap().unwrap();
            let expected = url::Url::from_file_path(std::fs::canonicalize(target).unwrap()).unwrap();
            assert_eq!(opened, expected.as_str());
        }
    }

    #[test]
    fn a_reference_with_several_pdfs_opens_its_first() {
        let directory = tempfile::tempdir().unwrap();
        for name in ["main.pdf", "supplement.pdf"] {
            std::fs::write(directory.path().join(name), "%PDF-1.7\n").unwrap();
        }
        let path = directory.path().join("invented.bib");
        std::fs::write(
            &path,
            "@book{two,title={Two},file={:main.pdf:PDF;:supplement.pdf:PDF}}\n",
        )
        .unwrap();
        let engine = Engine::new().unwrap();
        engine
            .dispatch(
                crate::Method::Libraries,
                &serde_json::json!({"action":"open-file","path":path}),
                &Cancellation::default(),
            )
            .unwrap();
        let state = engine.state().unwrap();
        let item = select(
            state.index.snapshot(),
            &state.libraries,
            &ItemSelector::Key("two".into()),
        )
        .unwrap()
        .object
        .id()
        .clone();
        let opened = engine.reference_pdf(&item, &Cancellation::default()).unwrap().unwrap();
        assert!(opened.ends_with("/main.pdf"), "{opened}");
    }
}
