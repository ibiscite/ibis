//! One `.bib` kept in step with chosen references, for Overleaf's Git or
//! Dropbox sync or any project that compiles against a file (the `export-bib`
//! method). The same references always give the same bytes: entries sorted by
//! citation key, each with the key its library gives it, so a repeated run
//! changes nothing and a synced folder sees no edit. Nothing is written when
//! the bytes would not change, and a write replaces the whole file at once.
//! Ibis only replaces a file it wrote before, which its first line says.
use super::share::written;
use super::*;
use crate::request::ItemSelector;
use ibis_core::syntax::BibDialect;
use ibis_os::atomic_file::AtomicFile;
use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// The most references one `.bib` holds.
pub const MAX_ITEMS: usize = 100_000;

/// The first line of a file Ibis keeps; Ibis replaces only files that start with it.
pub const BIB_MARKER: &str = "% Kept by Ibis. Rewritten from your library; edit the library instead.\n";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportBibRequest {
    /// The references. Omit with `document`.
    #[serde(default)]
    #[schemars(length(min = 1, max = 100000))]
    pub items: Vec<ItemSelector>,
    /// An absolute manuscript path: use the keys it cites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<PathBuf>,
    /// The `.bib` file to keep, as an absolute path in a folder that exists.
    /// An existing file is replaced only if Ibis wrote it. Omitted, nothing
    /// is written and the BibTeX comes back in the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<PathBuf>,
    /// The dialect to write. Omitted, the project's: biblatex when the
    /// manuscript, the kept file or a library the references come from uses
    /// it, else classic BibTeX.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialect: Option<BibDialect>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ExportBibResult {
    /// The citation keys in the file, sorted.
    pub keys: Vec<String>,
    /// The dialect the file is written in.
    pub dialect: BibDialect,
    /// The file was created or changed. False when it already held these bytes
    /// or when no destination was given.
    pub written: bool,
    /// The whole BibTeX text, so it can be copied or compared.
    pub bibtex: String,
    /// References left out, by place in the request: no citation key, a key
    /// another reference already has, or no BibTeX entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<usize>,
}

impl ExportBibResult {
    pub fn complete(&self) -> bool {
        self.left_out.is_empty()
    }
}

impl Engine {
    pub fn export_bib(
        &self,
        request: &ExportBibRequest,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ExportBibResult>, EngineError> {
        cancel.check()?;
        if request.document.is_some() != request.items.is_empty() {
            return Err(error(ErrorCode::BadInput));
        }
        let destination = request.destination.as_deref().map(keep_path).transpose()?;
        let (state, selectors): (_, Cow<[ItemSelector]>) = if let Some(document) = &request.document {
            let scanned = self.share_manuscript(document, cancel)?;
            let selectors = scanned
                .found()
                .into_iter()
                .map(|found| ItemSelector::Id(found.item.clone()))
                .collect();
            (scanned.state, Cow::Owned(selectors))
        } else {
            (self.state()?, Cow::Borrowed(request.items.as_slice()))
        };
        if selectors.len() > MAX_ITEMS {
            return Err(error(ErrorCode::ResourceLimit));
        }
        let snapshot = state.index.snapshot();
        // Each reference once; sorted by its key, so the order never depends on the request.
        let mut picks: Vec<(usize, String, SnapshotObject)> = Vec::new();
        let mut left_out = Vec::new();
        let mut taken = std::collections::HashMap::new();
        for (index, selector) in selectors.iter().enumerate() {
            let selected = select(snapshot, &state.libraries, selector)?;
            let LibraryObject::Record(record) = &selected.object else {
                return Err(error(ErrorCode::NotFound));
            };
            let Ok(Some(key)) = record.citation_key().map(|key| key.map(str::to_owned)) else {
                left_out.push(index);
                continue;
            };
            match taken.get(&key) {
                Some(first) if first == selected.object.id() => {}
                Some(_) => left_out.push(index),
                None => {
                    taken.insert(key.clone(), selected.object.id().clone());
                    picks.push((index, key, selected.clone()));
                }
            }
        }
        picks.sort_by(|left, right| left.1.cmp(&right.1));
        let dialect = self.bib_dialect(
            request.dialect,
            request.document.as_deref(),
            destination.as_deref(),
            picks.iter().map(|(_, _, pick)| &pick.object.id().library),
        );
        let mut source_health = health::SourceHealth::of(state.libraries.values());
        if !picks.is_empty() {
            source_health = health::SourceHealth::of(
                state
                    .libraries
                    .values()
                    .filter(|library| picks.iter().any(|(_, _, pick)| pick.object.id().library == library.id)),
            );
        }
        // Each part is no larger than one citation request, and each entry is
        // checked as cite checks it.
        let mut keys = Vec::new();
        let mut entries = Vec::new();
        for part in picks.chunks(ibis_core::syntax::MAX_CITATION_ITEMS) {
            cancel.check()?;
            let items: Vec<CitationItem> = part
                .iter()
                .map(|(_, _, pick)| CitationItem {
                    item: pick.object.id().clone(),
                    expected_cite: Some(pick.fingerprints.cite.clone()),
                    form: None,
                    locator: None,
                    prefix: vec![],
                    suffix: vec![],
                    suppress_author: false,
                    annotation: None,
                    expected_annotation_cite: None,
                })
                .collect();
            let rendered = match self.prepare_pack_in_state(
                &state,
                &CitationRequest {
                    strict: false,
                    items,
                    keep_order: true,
                    output: dialect.output(),
                    form: CitationForm::Normal,
                    input_language: None,
                    output_locale: None,
                },
                false,
                cancel,
            ) {
                Ok(rendered) => rendered.value,
                Err(failure) if failure.citation_error.is_some() => {
                    left_out.extend(part.iter().map(|(index, _, _)| *index));
                    continue;
                }
                Err(failure) => return Err(failure),
            };
            let shown: Vec<usize> = rendered
                .outcomes
                .iter()
                .filter_map(|outcome| match outcome {
                    ItemOutcome::Rendered { item } => Some(*item),
                    _ => None,
                })
                .collect();
            if !rendered.text.trim().is_empty() {
                entries.push(rendered.text.trim_end().to_owned());
            }
            for (at, (index, key, _)) in part.iter().enumerate() {
                if shown.contains(&at) {
                    keys.push(key.clone());
                } else {
                    left_out.push(*index);
                }
            }
        }
        let body = entries.join("\n\n");
        left_out.sort_unstable();
        let mut bibtex = String::from(BIB_MARKER);
        if !body.trim().is_empty() {
            bibtex.push('\n');
            bibtex.push_str(body.trim_end());
            bibtex.push('\n');
        }
        let mut written = false;
        if let Some(path) = &destination {
            cancel.check()?;
            written = keep(path, bibtex.as_bytes())?;
        }
        Ok(health::Checked {
            source_health,
            value: ExportBibResult {
                keys,
                dialect,
                written,
                bibtex,
                left_out,
            },
        })
    }
}

impl Engine {
    /// The dialect a `.bib` is written in: the one chosen; else the kept
    /// `file`'s own, once it holds entries, so a rerun never flips it; else
    /// biblatex when the manuscript loads it or a library the references
    /// come from is written in it; else classic BibTeX.
    pub(crate) fn bib_dialect<'a>(
        &self,
        chosen: Option<BibDialect>,
        document: Option<&Path>,
        kept: Option<&Path>,
        libraries: impl IntoIterator<Item = &'a LibraryId>,
    ) -> BibDialect {
        if let Some(dialect) = chosen.or_else(|| kept.and_then(written_dialect)) {
            return dialect;
        }
        if document
            .and_then(|path| crate::write::bib::read(path).ok())
            .is_some_and(|text| loads_biblatex(&text))
        {
            return BibDialect::Biblatex;
        }
        let mut seen = std::collections::BTreeSet::new();
        let biblatex = libraries
            .into_iter()
            .filter(|library| seen.insert(*library))
            .filter_map(|library| self.file_path(library).ok().flatten())
            .any(|path| written_dialect(&path) == Some(BibDialect::Biblatex));
        if biblatex {
            BibDialect::Biblatex
        } else {
            BibDialect::Bibtex
        }
    }
}

/// A `bibtex` output that names no dialect, given the project's.
pub(crate) fn name_dialect(output: &mut OutputSpec, dialect: impl FnOnce() -> BibDialect) {
    if matches!(output, OutputSpec::Key { syntax, command: None } if syntax == "bibtex") {
        *output = dialect().output();
    }
}

/// A LaTeX manuscript that loads biblatex, or a style package built on it,
/// or adds a resource as biblatex does.
fn loads_biblatex(text: &str) -> bool {
    text.lines()
        .map(|line| line.split('%').next().unwrap_or_default())
        .any(|line| {
            line.contains("\\addbibresource")
                || ["\\usepackage", "\\RequirePackage"].iter().any(|command| {
                    line.split(command).skip(1).any(|rest| {
                        rest.split_once('{')
                            .and_then(|(_, names)| names.split_once('}'))
                            .is_some_and(|(names, _)| {
                                names.split(',').any(|name| {
                                    let name = name.trim();
                                    name == "biblatex" || name.starts_with("biblatex-")
                                })
                            })
                    })
                })
        })
}

/// The dialect a `.bib` with entries is written in: biblatex by its
/// extension or by entry types and fields only biblatex reads.
fn written_dialect(path: &Path) -> Option<BibDialect> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if extension == "biblatex" {
        return Some(BibDialect::Biblatex);
    }
    if extension != "bib" && extension != "bibtex" {
        return None;
    }
    let text = crate::write::bib::read(path).ok()?;
    let file = ibis_sources::bibtex_edit::BibFile::read(&text).ok()?;
    (!file.entries().is_empty()).then(|| {
        if file.uses_biblatex() {
            BibDialect::Biblatex
        } else {
            BibDialect::Bibtex
        }
    })
}

/// An absolute path in a folder that exists. A file already there is allowed:
/// whether it may be replaced is decided at the write.
fn keep_path(path: &Path) -> Result<PathBuf, EngineError> {
    let invalid = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationUnwritable);
    let name = path.file_name().ok_or_else(invalid)?;
    if !path.is_absolute() {
        return Err(invalid());
    }
    let parent = path
        .parent()
        .ok_or_else(invalid)?
        .canonicalize()
        .map_err(|_| invalid())?;
    Ok(parent.join(name))
}

/// Write `bytes` to `path` unless it already holds them. True when it wrote.
fn keep(path: &Path, bytes: &[u8]) -> Result<bool, EngineError> {
    let refused = || EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationExists);
    match std::fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => return Err(refused()),
        Ok(_) => {
            let current = std::fs::read(path).map_err(|failure| written(&failure))?;
            if current == bytes {
                return Ok(false);
            }
            // Never replace a `.bib` someone wrote by hand.
            if !current.is_empty() && !current.starts_with(BIB_MARKER.as_bytes()) {
                return Err(refused());
            }
        }
        Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => {}
        Err(failure) => return Err(written(&failure)),
    }
    AtomicFile::new(path, bytes)
        .and_then(AtomicFile::replace)
        .map_err(|failure| written(&failure))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::loads_biblatex;

    #[test]
    fn a_manuscript_loads_biblatex_only_outside_comments() {
        for text in [
            "\\usepackage{biblatex}",
            "\\usepackage[style=authoryear, backend=biber]{csquotes, biblatex}",
            "\\RequirePackage{biblatex}",
            "\\addbibresource{invented.bib}",
            "\\usepackage{biblatex-chicago}",
        ] {
            assert!(loads_biblatex(text), "{text}");
        }
        for text in [
            "% \\usepackage{biblatex}",
            "\\usepackage{natbib}\n\\bibliography{invented}",
            "\\usepackage{biblatexish}",
            "Invented prose about biblatex.",
        ] {
            assert!(!loads_biblatex(text), "{text}");
        }
    }
}
