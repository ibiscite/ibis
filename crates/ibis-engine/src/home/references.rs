use super::Work;
use super::document::{absolute, style};
use crate::request::ShareRequest;
use crate::settings;
use ibis_core::contract::home::*;
use ibis_core::contract::{
    CitationForm, CitationItem, CitationRequest, CitationResult, ItemOutcome, ItemRef, LibraryObject, OutputSpec,
    Snapshot,
};
use ibis_os::atomic_file::AtomicFile;
use ibis_os::scratch::{Area, Scratch};
use std::path::{Path, PathBuf};
use std::{
    io,
    time::{Duration, SystemTime},
};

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

const PACKS: Area = Area::tree("ibis-pack-");
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Removes staged packs older than a day and returns their folder, which it does not create.
pub(crate) fn clear_old_packs() -> io::Result<PathBuf> {
    let root = crate::identity::cache_dir()
        .ok_or(io::ErrorKind::NotFound)?
        .join("staged-packs");
    PACKS.sweep(&root, SystemTime::now(), |age, _| age < DAY);
    Ok(root)
}

/// A library record's title as people read it, or its key when it has none.
pub(crate) fn record_title(snapshot: &Snapshot, item: &ItemRef) -> Option<String> {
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
    pub(super) sends: Vec<HomeSendOffer>,
    /// Copy as a formatted list only when no extra files were requested.
    pub(super) text: Option<String>,
    pub(super) html: Option<String>,
}

impl Work {
    /// Why a citation could not be made: what the first refused reference lacks, or `otherwise`.
    pub(crate) fn refused(&self, citation: &CitationResult, otherwise: &str) -> String {
        let error = citation.outcomes.iter().find_map(|outcome| match outcome {
            ItemOutcome::Refused { error, .. } => Some(error),
            _ => None,
        });
        match error {
            Some(error) => self.words.problem(error.problem()),
            None => self.words.get(otherwise),
        }
    }

    pub(crate) fn cite(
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

    pub(super) fn stage(&self, document: Option<&Path>) -> Result<Scratch, String> {
        let origin = document
            .map(|path| super::saving::Origin::read(&self.engine, path, &self.cancel))
            .transpose()
            .map_err(|error| self.words.error(error))?;
        let origin = origin.map(std::sync::Arc::new);
        self.progress.update(|job, _| job.origin = origin);
        clear_old_packs()
            .and_then(|root| {
                ibis_os::paths::private_folder(&root)?;
                PACKS.create(&root)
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
        let sends = self.send_offers(review.sending)?;
        stage
            .hand_off()
            .map_err(|_| self.words.get("picker-native-request-failed"))?;
        Ok(StagedPack {
            references: review.titles.len(),
            files: pack.files.len(),
            preview: review.preview,
            exclusions,
            bytes: pack.total_bytes,
            filename,
            path: path.to_string_lossy().into_owned(),
            sends,
            text: review.text,
            html: review.html,
        })
    }

    pub(crate) fn write_references(
        &self,
        destination: &str,
        there: Option<crate::service::SeenFile>,
        bytes: &[u8],
    ) -> Result<(), String> {
        self.phase("home-saving")?;
        let path = absolute(destination, self.words)?;
        let path = if there.is_some() {
            path.to_owned()
        } else {
            crate::service::destination_path(path).map_err(|error| self.words.error(error))?
        };
        let file_error = |error| self.words.error(crate::write::not_created(error));
        let staged = AtomicFile::export(&path, bytes).map_err(file_error)?;
        self.cancel.check().map_err(|error| self.words.error(error))?;
        let stored = staged.stored().map_err(file_error)?;
        crate::service::place_copy(Some(&self.settings), "export-references", stored, &path, there, || {
            !self.cancel.is_cancelled() && self.still_here().is_ok()
        })
        .map_err(|error| self.words.error(error))
    }
}

#[cfg(test)]
#[test]
fn startup_leaves_new_packs_and_reclaims_expired_ones_only_with_proof() {
    let root = clear_old_packs().unwrap();
    ibis_os::paths::private_folder(&root).unwrap();
    let live = PACKS.create(&root).unwrap();
    let pack = PACKS.create(&root).unwrap();
    let path = pack.path().to_owned();
    let folder = path.join("pack");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("list.bib"), "invented").unwrap();
    pack.hand_off().unwrap();
    let other = tempfile::Builder::new().prefix("ibis-pack-").tempdir_in(&root).unwrap();
    std::fs::write(other.path().join("notes"), "unrelated").unwrap();
    crate::Engine::new().unwrap();
    assert!(folder.join("list.bib").exists());
    let expire = |dir: &Path| {
        std::fs::File::options()
            .write(true)
            .open(dir.with_extension("owner"))
            .unwrap()
            .set_modified(SystemTime::now() - DAY - Duration::from_secs(60))
            .unwrap();
    };
    expire(&path);
    expire(live.path());
    crate::Engine::new().unwrap();
    // Another test's engine may be the one that is clearing it.
    let started = std::time::Instant::now();
    while path.with_extension("owner").exists() && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(live.path().exists());
    assert!(!path.exists() && !path.with_extension("owner").exists());
    assert!(other.path().join("notes").exists());
}
