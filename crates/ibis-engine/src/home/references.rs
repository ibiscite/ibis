use super::Work;
use super::document::{absolute, export_output, export_text, report, style};
use crate::picker::session::palette::Links;
use crate::request::ShareRequest;
use crate::{outputs, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, CitationResult, ItemOutcome, ItemRef, LibraryObject, OutputSpec,
    Snapshot,
};
use ibis_core::destination::AppId;
use ibis_os::atomic_file::AtomicFile;
use std::path::{Path, PathBuf};
use std::{fs, io, time::Duration};

fn citing(
    items: Vec<ItemRef>,
    output: OutputSpec,
    form: CitationForm,
    output_locale: Option<String>,
) -> CitationRequest {
    CitationRequest {
        strict: false,
        items: items.into_iter().map(CitationItem::new).collect(),
        form,
        keep_order: true,
        output,
        input_language: None,
        output_locale,
    }
}

/// Removes staged packs older than a day and returns their folder, which it does not create.
pub(crate) fn clear_old_packs() -> io::Result<PathBuf> {
    let root = crate::identity::cache_dir()
        .ok_or(io::ErrorKind::NotFound)?
        .join("staged-packs");
    for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("ibis-pack-")
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
            && entry
                .metadata()
                .and_then(|info| info.modified())
                .and_then(|time| time.elapsed().map_err(io::Error::other))
                .is_ok_and(|age| age > Duration::from_secs(24 * 60 * 60))
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(root)
}

/// A library record's title as people read it, or its key when it has none.
pub(super) fn record_title(snapshot: &Snapshot, item: &ItemRef) -> Option<String> {
    let LibraryObject::Record(record) = &snapshot.get(item)?.object else {
        return None;
    };
    Some(record.summary().title.unwrap_or_else(|| item.key.clone()))
}

/// A pack written to temporary storage. A later job never replaces it while
/// a recipient can still read it.
pub(super) struct StagedPack {
    pub(super) references: usize,
    pub(super) files: usize,
    pub(super) preview: Vec<String>,
    pub(super) exclusions: Vec<String>,
    pub(super) bytes: u64,
    pub(super) filename: String,
    pub(super) path: String,
    pub(super) uploads: Vec<HomeUploadOffer>,
    /// Copy as a formatted list only when no extra files were requested.
    pub(super) text: Option<String>,
    pub(super) html: Option<String>,
}

impl Work {
    pub(super) fn copy(
        &self,
        items: Vec<ItemRef>,
        app: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        self.phase("home-copying")?;
        let app = app.map(|id| AppId {
            system: crate::SYSTEM,
            id,
        });
        let choice = crate::format::choose(saved, app.as_ref());
        let output = if outputs::named(&choice.output).is_some_and(|entry| entry.exports_records || entry.zotero_items)
        {
            OutputSpec::Csl {
                style: outputs::DEFAULT_STYLE.into(),
            }
        } else {
            choice.output
        };
        let count = items.len();
        let citation = self.cite(
            items,
            output,
            CitationForm::Normal,
            saved.portable.citation_locale.clone(),
        )?;
        let copied = citation
            .copy_content(count)
            .ok_or_else(|| self.refused(&citation, "error-bad-input"))?;
        Ok(HomeResult::Copied {
            text: copied.text.to_owned(),
            html: copied.html.map(str::to_owned),
            rtf: copied.rtf.map(str::to_owned),
            message: self.words.get("home-copied"),
        })
    }

    pub(super) fn bibliography(
        &self,
        items: Vec<ItemRef>,
        selected: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        self.phase("home-copying")?;
        let count = items.len();
        let citation = self.cite(
            items,
            OutputSpec::Csl {
                style: selected.unwrap_or_else(|| style(saved)),
            },
            CitationForm::BibliographyOnly,
            saved.portable.citation_locale.clone(),
        )?;
        let content = citation
            .copy_content(count)
            .ok_or_else(|| self.refused(&citation, "error-bad-input"))?;
        Ok(HomeResult::Bibliography {
            text: content.text.to_owned(),
            html: content.html.map(str::to_owned),
            rtf: content.rtf.map(str::to_owned),
        })
    }

    pub(super) fn open_reference(&self, item: ItemRef) -> Result<HomeResult, String> {
        self.phase("home-opening")?;
        let uri = match Links::for_reference(&self.engine, Some(&item), None, &self.cancel).open {
            Some(uri) => Some(uri),
            None => self
                .engine
                .reference_pdf(&item, &self.cancel)
                .map_err(|error| self.words.error(error))?,
        };
        self.cancel.check().map_err(|error| self.words.error(error))?;
        match uri {
            Some(uri) if uri.starts_with("zotero:") => Ok(HomeResult::Open { uri }),
            // Only a PDF on this computer has a file link. When a PDF the library
            // names is not there, the Reader says so and offers the web page.
            uri if uri.as_ref().is_some_and(|uri| uri.starts_with("file:")) || self.engine.names_pdf(&item) => {
                Ok(HomeResult::Read { item })
            }
            Some(uri) => Ok(HomeResult::Open { uri }),
            None => Err(self.words.get("home-no-reference-link")),
        }
    }

    pub(super) fn export_references(
        &self,
        items: Vec<ItemRef>,
        format: HomeExportFormat,
        destination: String,
        selected: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        self.phase("home-exporting")?;
        let count = items.len();
        let output = export_output(format, selected, saved);
        let form = if matches!(output, OutputSpec::Csl { .. }) {
            CitationForm::BibliographyOnly
        } else {
            CitationForm::Normal
        };
        let references = self.cite(items, output, form, saved.portable.citation_locale.clone())?;
        if references.copy_content(count).is_none() {
            return Err(self.refused(&references, "home-export-empty"));
        }
        self.write_new(&destination, export_text(format, &references).as_bytes())?;
        let summary = super::document::export_summary(self.words, self.words.get("home-exported"), &references);
        Ok(report(summary, Vec::new(), Some(destination)))
    }

    /// Why a citation could not be made: what the first refused reference lacks, or `otherwise`.
    fn refused(&self, citation: &CitationResult, otherwise: &str) -> String {
        let error = citation.outcomes.iter().find_map(|outcome| match outcome {
            ItemOutcome::Refused { error, .. } => Some(error),
            _ => None,
        });
        match error {
            Some(error) => self.words.problem(error.problem()),
            None => self.words.get(otherwise),
        }
    }

    pub(super) fn cite(
        &self,
        items: Vec<ItemRef>,
        output: OutputSpec,
        form: CitationForm,
        output_locale: Option<String>,
    ) -> Result<CitationResult, String> {
        self.engine
            .cite(&citing(items, output, form, output_locale), &self.cancel)
            .map_err(|error| self.words.error(error))
    }

    /// The same for a file made to share.
    pub(super) fn cite_to_share(&self, items: Vec<ItemRef>, output: OutputSpec) -> Result<CitationResult, String> {
        self.engine
            .cite_to_share(&citing(items, output, CitationForm::Normal, None), &self.cancel)
            .map_err(|error| self.words.error(error))
    }

    pub(super) fn stage(&self, document: Option<&Path>) -> Result<tempfile::TempDir, String> {
        let origin = document
            .map(|path| super::saving::Origin::read(&self.engine, path, &self.cancel))
            .transpose()
            .map_err(|error| self.words.error(error))?;
        let origin = origin.map(std::sync::Arc::new);
        self.progress.update(|job, _| job.origin = origin);
        clear_old_packs()
            .and_then(|root| {
                ibis_os::paths::private_folder(&root)?;
                tempfile::Builder::new().prefix("ibis-pack-").tempdir_in(root)
            })
            .map_err(|_| self.words.get("picker-native-request-failed"))
    }

    pub(super) fn remember_document(&self, document: crate::service::PackedDocument) {
        let reviewed = std::sync::Arc::new(document);
        self.progress.update(|job, _| job.reviewed = Some(reviewed));
    }

    pub(super) fn stage_pack(
        &self,
        source: HomePackSource,
        choice: &HomeShareChoice,
        saved: &settings::Settings,
    ) -> Result<StagedPack, String> {
        self.phase("home-packing")?;
        let (items, document) = self.pack_items(source, saved)?;
        let mut filename = document
            .as_deref()
            .and_then(std::path::Path::file_stem)
            .and_then(|name| name.to_str())
            .filter(|name| !matches!(*name, "." | ".."))
            .map_or_else(|| self.words.get("home-references-filename"), str::to_owned);
        if !choice.folder {
            filename.push_str(".zip");
        }
        let stage = self.stage(document.as_deref())?;
        let path = stage.path().join(&filename);
        let mut review = crate::service::PackReview {
            previous: self.checked.as_ref().and_then(|doc| doc.pack.clone()),
            ..Default::default()
        };
        // Only this document's own check says what the pack may hold.
        if let Some(checked) = &self.checked
            && document.as_deref() == Some(std::path::Path::new(&checked.path))
        {
            review.expected = Some((checked.fingerprint.clone(), checked.items()));
        }
        let own = match document.as_deref() {
            // Read again, the bibliography could hold another work under a key that was compared.
            Some(path) if !self.compared => self.named_bibliography(path)?,
            _ => None,
        };
        let pack = own
            .as_ref()
            .unwrap_or(&self.engine)
            .share_with_review(
                &ShareRequest {
                    items: items.into_iter().map(crate::request::ItemSelector::Id).collect(),
                    document,
                    pdfs: choice.pdfs,
                    reference_files: choice.reference_files,
                    style: Some(choice.style.clone().unwrap_or_else(|| style(saved))),
                    output_locale: saved.portable.citation_locale.clone(),
                    folder: choice.folder,
                    numbered: choice.numbered,
                    destination: Some(path.clone()),
                    dialect: None,
                    sources: false,
                },
                &self.cancel,
                Some(&mut review),
            )
            .map_err(|error| {
                if review.expected.is_some()
                    && error.reason == Some(ibis_core::contract::ErrorReason::DocumentCitations)
                {
                    self.words.get("home-document-changed")
                } else {
                    self.words.error(error)
                }
            })?
            .value;
        self.remember_pack(&path, choice.folder, &pack.files)?;
        if let Some(doc) = review.document {
            self.remember_document(doc);
        }
        let mut exclusions = Vec::new();
        for key in review.unresolved {
            exclusions.push(self.words.with("home-pack-unresolved", &[("key", &key)]));
        }
        for (field, title) in review.withheld {
            let what = self.words.get(&crate::catalogue::id("loss", field));
            exclusions.push(
                self.words
                    .with("pack-withheld", &[("what", &what), ("reference", &title)]),
            );
        }
        for (file, title) in review.omitted {
            exclusions.push(
                self.words
                    .with("home-pack-excluded", &[("file", file), ("title", &title)]),
            );
        }
        for title in review.ris_dates_shortened {
            exclusions.push(self.words.with("home-pack-ris-date-shortened", &[("title", &title)]));
        }
        for (id, titles) in [
            ("home-pack-no-files", review.missing),
            ("home-pack-some-files", review.partial),
        ] {
            exclusions.extend(titles.iter().map(|title| self.words.with(id, &[("title", title)])));
        }
        self.cancel.check().map_err(|error| self.words.error(error))?;
        // Native sheets, drags and clipboard recipients can read after this
        // window or process exits. Keep the staging directory for a day.
        let uploads = self.upload_offers(review.upload)?;
        let _ = stage.keep();
        Ok(StagedPack {
            references: review.titles.len(),
            files: pack.files.len(),
            preview: review.preview,
            exclusions,
            bytes: pack.total_bytes,
            filename,
            path: path.to_string_lossy().into_owned(),
            uploads,
            text: review.text,
            html: review.html,
        })
    }

    pub(super) fn write_new(&self, destination: &str, bytes: &[u8]) -> Result<(), String> {
        self.phase("home-saving")?;
        let path = crate::service::destination_path(absolute(destination, self.words)?)
            .map_err(|error| self.words.error(error))?;
        let file_error = |error| self.words.error(crate::write::not_created(error));
        let staged = AtomicFile::export(&path, bytes).map_err(file_error)?;
        self.cancel.check().map_err(|error| self.words.error(error))?;
        let stored = staged.stored().map_err(file_error)?;
        crate::service::place_copy(&self.settings, "export-references", stored, &path, None, || {
            !self.cancel.is_cancelled()
        })
        .map_err(|error| self.words.error(error))
    }
}
