use super::Work;
use super::document::{absolute, export_output, export_text, report, style};
use crate::library::store::LocalLibrary;
use crate::picker::session::palette::Links;
use crate::request::ShareRequest;
use crate::{outputs, recents, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, CitationResult, EngineError, ErrorCode, ErrorReason, ItemOutcome,
    ItemRef, LibraryObject, OutputSpec, Snapshot,
};
use ibis_core::destination::AppId;
use ibis_os::atomic_file::AtomicFile;
use std::{fs, io, path::PathBuf, time::Duration};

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
    Some(
        record
            .csl
            .get("title")
            .and_then(serde_json::Value::as_str)
            .map(ibis_core::model::strip_markup)
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| item.key.clone()),
    )
}

impl Work {
    pub(super) fn history_off(&self) -> HomeResult {
        HomeResult::Cited {
            groups: Vec::new(),
            scopes: Vec::new(),
            message: self.words.get("home-history-off"),
        }
    }

    pub(super) fn cited(&self) -> Result<HomeResult, String> {
        self.phase("home-reading-history")?;
        let enabled = || {
            settings::load(&self.settings)
                .cites()
                .is_ok_and(|current| current.portable.recent_citations())
        };
        if !enabled() {
            return Ok(self.history_off());
        }
        let history;
        let groups = if let Some(opening) = &self.opening {
            opening
        } else {
            history = recents::List::open(self.settings.with_file_name("recents.json"), true);
            history.groups()
        };
        let snapshot = self.engine.snapshot().map_err(|error| self.words.error(error))?;
        let grants = crate::grants::Grants::beside(&self.settings);
        let groups: Vec<_> = groups
            .iter()
            .filter_map(|group| {
                let references: Vec<_> = group
                    .items
                    .iter()
                    .filter_map(|item| {
                        Some(HomeReference {
                            item: item.clone(),
                            title: record_title(&snapshot, item)?,
                        })
                    })
                    .collect();
                if references.is_empty() {
                    return None;
                }
                let app = AppId {
                    system: crate::SYSTEM,
                    id: group.app.clone(),
                };
                let app_name = grants.app_name(&app);
                let title = group.document.as_ref().map_or_else(
                    || app_name.clone(),
                    |document| {
                        self.words
                            .with("home-cited-group", &[("document", &document.name), ("app", &app_name)])
                    },
                );
                Some(HomeCitedGroup {
                    app: Some(app.id),
                    title,
                    references,
                })
            })
            .collect();
        if enabled() {
            Ok(HomeResult::Cited {
                scopes: self.words.cited_scopes(&groups),
                groups,
                message: self.words.get("home-no-citations"),
            })
        } else {
            Ok(self.history_off())
        }
    }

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
        let choice = crate::format::choose(saved, app.as_ref()).id;
        let output = outputs::or_default(choice.as_deref());
        let output = if output.entries || output.exports_records || output.zotero_items {
            OutputSpec::Csl {
                style: outputs::DEFAULT_STYLE.into(),
            }
        } else {
            output.output.clone()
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
            .ok_or_else(|| self.words.error(ErrorCode::BadInput.into()))?;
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
            .ok_or_else(|| self.words.error(ErrorCode::BadInput.into()))?;
        Ok(HomeResult::Bibliography {
            text: content.text.to_owned(),
            html: content.html.map(str::to_owned),
            rtf: content.rtf.map(str::to_owned),
        })
    }

    pub(super) fn open_reference(&self, item: ItemRef) -> Result<HomeResult, String> {
        self.phase("home-opening")?;
        let saved = LocalLibrary::saved_pdf(&self.settings, &item, None, &self.cancel);
        if saved.map_err(|error| self.words.error(error))?.is_some() {
            return Ok(HomeResult::Read { item });
        }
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
            for outcome in &references.outcomes {
                if let ItemOutcome::Refused { error, .. } = outcome {
                    return Err(self.words.problem(error.problem()));
                }
            }
            return Err(self.words.get("home-export-empty"));
        }
        self.write_new(&destination, export_text(format, &references).as_bytes())?;
        Ok(report(self.words.get("home-exported"), Vec::new(), Some(destination)))
    }

    fn cite(
        &self,
        items: Vec<ItemRef>,
        output: OutputSpec,
        form: CitationForm,
        output_locale: Option<String>,
    ) -> Result<CitationResult, String> {
        self.engine
            .cite(
                &CitationRequest {
                    strict: false,
                    items: items
                        .into_iter()
                        .map(|item| CitationItem {
                            item,
                            expected_cite: None,
                            form: None,
                            locator: None,
                            prefix: Vec::new(),
                            suffix: Vec::new(),
                            suppress_author: false,
                            annotation: None,
                            expected_annotation_cite: None,
                        })
                        .collect(),
                    form,
                    keep_order: true,
                    output,
                    input_language: None,
                    output_locale,
                },
                &self.cancel,
            )
            .map_err(|error| self.words.error(error))
    }

    pub(super) fn share(
        &self,
        source: HomePackSource,
        choice: HomePackOptions,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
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
        let stage = clear_old_packs()
            .and_then(|root| {
                ibis_os::paths::private_folder(&root)?;
                tempfile::Builder::new().prefix("ibis-pack-").tempdir_in(root)
            })
            .map_err(|_| self.words.get("picker-native-request-failed"))?;
        let path = stage.path().join(&filename);
        let mut review = crate::service::PackReview::default();
        let pack = self
            .engine
            .share_with_review(
                &ShareRequest {
                    items,
                    document,
                    pdfs: choice.pdfs,
                    reference_files: choice.reference_files,
                    style: Some(choice.style.unwrap_or_else(|| style(saved))),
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
            .map_err(|error| self.words.error(error))?
            .value;
        let mut exclusions = Vec::new();
        for key in review.unresolved {
            exclusions.push(self.words.with("home-pack-unresolved", &[("key", &key)]));
        }
        for (file, title) in review.omitted {
            exclusions.push(
                self.words
                    .with("home-pack-excluded", &[("file", file), ("title", &title)]),
            );
        }
        for (id, titles) in [
            ("home-pack-no-files", review.missing),
            ("home-pack-some-files", review.partial),
        ] {
            exclusions.extend(titles.iter().map(|title| self.words.with(id, &[("title", title)])));
        }
        let summary = self.words.with(
            "home-pack-total",
            &[
                ("summary", &self.pack_summary(review.titles.len(), review.attachments)),
                ("files", &pack.files.len().to_string()),
                ("bytes", &pack.total_bytes.to_string()),
            ],
        );
        self.cancel.check().map_err(|error| self.words.error(error))?;
        // Native sheets, drags and clipboard recipients can read after this
        // window or process exits. Keep the staging directory for a day.
        let uploads = self.upload_offers(review.upload)?;
        let _ = stage.keep();
        let handoff = HomeHandoff {
            uploads,
            filename: filename.clone(),
            path: path.to_string_lossy().into_owned(),
            text: review.text,
            html: review.html,
        };
        Ok(self.review_pack(
            HomePack {
                acknowledge: None,
                handoff: None,
                filename,
                summary,
                titles: review.titles,
                files: pack.files.into_iter().map(|file| file.path).collect(),
                exclusions,
            },
            handoff,
        ))
    }

    pub(super) fn start_references(&self, destination: String) -> Result<HomeResult, String> {
        if !is_bibtex(&destination) {
            return Err(self.words.get("home-reference-library"));
        }
        self.write_new(&destination, b"")?;
        Ok(HomeResult::Library {
            path: destination,
            message: self.words.get("home-library-created"),
        })
    }

    pub(super) fn write_new(&self, destination: &str, bytes: &[u8]) -> Result<(), String> {
        self.phase("home-saving")?;
        let path = crate::service::destination_path(absolute(destination, self.words)?)
            .map_err(|error| self.words.error(error))?;
        let file_error = |error: std::io::Error| {
            self.words.error(EngineError::because(
                ErrorCode::BadInput,
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    ErrorReason::DestinationExists
                } else {
                    ErrorReason::DestinationUnwritable
                },
            ))
        };
        let staged = AtomicFile::new(&path, bytes).map_err(file_error)?;
        self.cancel.check().map_err(|error| self.words.error(error))?;
        staged.create().map_err(file_error)
    }
}

fn is_bibtex(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
}
