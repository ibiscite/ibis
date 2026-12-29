use super::document::{export_output, export_text, style};
use super::*;
use HomeShareAs::*;
use ibis_core::contract::{CitationForm, ItemRef, OutputSpec};

pub(super) fn model(words: Words) -> HomeShareModel {
    let get = |id| words.get(id);
    HomeShareModel {
        words: HomeShareWords {
            title: get("home-share-pack"),
            as_label: get("home-share-as"),
            style: get("intent-style"),
            file_format: get("home-share-format"),
            copy: get("home-copy-pack"),
            save_as: get("preview-save-as"),
            open_with: get("home-open-with"),
            share: get("home-share-action"),
            cancel: get("home-cancel"),
            copied: get("picker-copied"),
            pdfs: get("home-share-pdfs"),
            reference_files: get("home-share-files"),
            numbered: get("home-pack-numbered"),
            folder: get("home-share-folder"),
            continue_without: get("home-share-continue"),
        },
    }
}

fn size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    } else if bytes >= 1024 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{bytes} B")
    }
}

/// Keep the file format for next time. This runs after the sheet has its
/// answer: a busy disk can hold the write for seconds.
pub(super) fn keeps_format(work: &Work) -> impl FnOnce(HomeExportFormat) + use<> {
    let (owner, path, cancel) = (work.owner.clone(), work.settings.clone(), work.cancel.clone());
    move |format| {
        let Some(owner) = owner else { return };
        if cancel.is_cancelled() || settings::load(&path).settings.device.share_format == Some(format) {
            return;
        }
        // A choice that could not be kept costs one more press next time.
        let _ = owner.change(|saved| {
            saved.device.share_format = Some(format);
            Ok::<_, settings::SettingsError>(())
        });
    }
}

impl Work {
    pub(super) fn prepare_share(
        &self,
        source: HomePackSource,
        mut choice: HomeShareChoice,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        let words = self.words;
        let document = match &source {
            HomePackSource::CheckedDocument { path } | HomePackSource::Document { path } => Some(Path::new(path)),
            _ => None,
        };
        let ways: Vec<_> = [
            (Bibliography, "picker-peek-entry"),
            (Citation, "picker-peek-citation"),
            (Links, "settings-about-links"),
            (ReferenceFile, "home-share-file"),
            (Pack, "home-share-bundle"),
        ]
        .into_iter()
        .filter(|(way, _)| document.is_none() || *way != Citation)
        .map(|(way, id)| HomeShareWay {
            way,
            label: words.get(id),
        })
        .collect();
        let way = choice
            .way
            .filter(|way| ways.iter().any(|w| w.way == *way))
            .unwrap_or(Bibliography);
        choice.way = Some(way);
        let has_style = matches!(way, Bibliography | Citation | Pack);
        choice.style = has_style.then(|| choice.style.take().unwrap_or_else(|| style(saved)));
        let mut formats = Vec::new();
        if way == ReferenceFile {
            formats = document::exports(words, document);
            formats.retain_mut(|entry| {
                let format = document::FORMATS.iter().find(|f| f.kind == entry.format);
                let Some(format) = format.filter(|f| f.preset != crate::outputs::READING_LIST) else {
                    return false;
                };
                // A menu exports it; here it is only named.
                if let Some(output) = crate::outputs::find(format.preset) {
                    entry.label = crate::picker::output_name(&output, words.0);
                }
                true
            });
        }
        choice.format = (way == ReferenceFile).then(|| {
            choice
                .format
                .or(saved.device.share_format)
                .filter(|f| formats.iter().any(|entry| entry.format == *f))
                .unwrap_or(HomeExportFormat::Bibtex)
        });
        if way != Pack {
            choice.pdfs = false;
            choice.numbered = false;
            choice.folder = false;
            choice.reference_files = false;
        }
        let scope = match &source {
            HomePackSource::Selection { .. } => "home-share-selected",
            HomePackSource::Draft { .. } => "home-share-picker",
            HomePackSource::CheckedDocument { .. } | HomePackSource::Document { .. } => "home-share-document",
            HomePackSource::Shown { query }
                if query.query.trim().is_empty()
                    && query.source.is_none()
                    && query.year.is_none()
                    && query.list.is_none()
                    && query.pdf.is_none() =>
            {
                "home-share-library"
            }
            HomePackSource::Shown { .. } => "home-share-matching",
        };
        let name = document
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned();
        let mut share = HomeShare {
            scope: String::new(),
            choice,
            ways,
            formats,
            has_style,
            preview: vec![],
            more: None,
            detail: None,
            exclusions: vec![],
            acknowledge: None,
            main: HomeShareMain::Copy,
            can_copy: false,
            handoff: None,
        };
        let (count, shown, mut handoff) = self.render_share(source, way, &mut share, saved)?;
        share.scope = catalogue::count_with(words.0, scope, count, &[("name", &name)]).unwrap_or_default();
        if shown > share.preview.len() {
            share.more = Some(words.counted("home-share-more", &[("count", shown - share.preview.len())]));
        }
        for line in &mut share.preview {
            *line = ibis_core::summary::capped(line, 4096);
        }
        if crate::wire::serialized_size(&handoff, crate::protocol::MAX_RESULT_BYTES / 2).is_err() {
            handoff.text = None;
            handoff.rtf = None;
            handoff.html = None;
        }
        share.can_copy = handoff.text.is_some();
        if !share.can_copy || matches!(way, ReferenceFile | Pack) {
            share.main = HomeShareMain::Save;
        }
        share.handoff = Some(handoff);
        Ok(self.review(HomeResult::Share { share }))
    }

    fn render_share(
        &self,
        source: HomePackSource,
        way: HomeShareAs,
        share: &mut HomeShare,
        saved: &settings::Settings,
    ) -> Result<(usize, usize, HomeShareHandoff), String> {
        let words = self.words;
        let choice = &share.choice;
        let format = choice.format.unwrap_or(HomeExportFormat::Bibtex);
        let mut handoff = HomeShareHandoff::default();
        let count;
        let shown;
        if way == Pack {
            let options = HomePackOptions {
                style: choice.style.clone(),
                folder: choice.folder,
                numbered: choice.numbered,
                pdfs: choice.pdfs,
                reference_files: choice.reference_files,
            };
            let of_document = matches!(
                source,
                HomePackSource::CheckedDocument { .. } | HomePackSource::Document { .. }
            );
            let (pack, out, preview, bytes) = self.stage_pack(source, options, saved)?;
            count = pack.titles.len();
            shown = count;
            share.preview = preview;
            share.exclusions = pack.exclusions;
            let label = words.get(if choice.folder {
                "home-pack-folder"
            } else {
                "home-pack-zip"
            });
            let bytes = std::fs::metadata(&out.path)
                .ok()
                .filter(|m| m.is_file())
                .map_or(bytes, |m| m.len());
            share.detail = Some(format!(
                "{label} · {} · {}",
                words.counted("home-share-file-count", &[("count", pack.files.len())]),
                size(bytes)
            ));
            if let Some(detail) = share.detail.as_mut().filter(|_| of_document) {
                detail.push('\n');
                detail.push_str(&words.get("home-share-pack-document"));
            }
            handoff.files.push(HomeShareFile {
                label,
                filename: out.filename,
                path: out.path,
            });
            handoff.uploads = out.uploads;
            handoff.text = out.text;
            handoff.html = out.html;
        } else {
            let (mut items, path) = self.pack_items(source, saved)?;
            if let Some(path) = path.as_deref() {
                // Only this document's own check says what it cites.
                let checked = self
                    .checked
                    .as_ref()
                    .filter(|checked| Path::new(&checked.path) == path)
                    .ok_or_else(|| words.get("home-document-changed"))?;
                if checked.unresolved > 0 {
                    share
                        .exclusions
                        .push(words.counted("home-share-unresolved", &[("count", checked.unresolved)]));
                }
                items = checked.items();
                let reviewed = crate::service::PackedDocument::for_export(
                    &self.engine,
                    path,
                    &checked.fingerprint,
                    &items,
                    checked.unresolved,
                    checked.pack.as_deref(),
                    &self.cancel,
                )
                .map_err(|_| words.get("home-document-changed"))?;
                self.remember_document(reviewed);
            }
            count = items.len();
            if count == 0 {
                return Err(words.get("home-export-empty"));
            }
            if count > ibis_core::syntax::MAX_CITATION_ITEMS {
                return Err(words.counted("home-share-limit", &[("count", ibis_core::syntax::MAX_CITATION_ITEMS)]));
            }
            let mut markdown = None;
            if way == Links {
                self.links(&items, &mut handoff, &mut share.exclusions)?;
                shown = handoff.text.as_ref().map_or(0, |text| text.lines().count());
            } else {
                let output = if way == ReferenceFile {
                    export_output(format, None, saved)
                } else {
                    OutputSpec::Csl {
                        style: choice.style.clone().unwrap_or_else(|| style(saved)),
                    }
                };
                let form = if way == Bibliography {
                    CitationForm::BibliographyOnly
                } else {
                    CitationForm::Normal
                };
                let rendered = if way == ReferenceFile {
                    self.cite_to_share(items, output)?
                } else {
                    self.cite(items, output, form, saved.portable.citation_locale.clone())?
                };
                rendered
                    .copy_content(count)
                    .ok_or_else(|| words.get("home-export-empty"))?;
                if way == ReferenceFile {
                    let text = export_text(format, &rendered).into_owned();
                    share.preview.push(first_entry(format, &text).to_owned());
                    handoff.text = Some(text);
                    // That file is one entry, shown whole.
                    shown = if format == HomeExportFormat::CitationCff {
                        1
                    } else {
                        count
                    };
                } else {
                    markdown = Some(if way == Bibliography {
                        export_text(HomeExportFormat::ReadingListMarkdown, &rendered).into_owned()
                    } else {
                        let mut text = String::new();
                        let runs = rendered
                            .display
                            .nodes
                            .iter()
                            .flat_map(|node| &node.content)
                            .collect::<Vec<_>>();
                        crate::service::markdown_runs(&mut text, &runs, &rendered.text);
                        text
                    });
                    handoff.text = Some(rendered.text);
                    handoff.html = rendered.html;
                    handoff.rtf = rendered.rtf;
                    shown = if way == Citation { 1 } else { count };
                }
            }
            self.stage_files(share, &mut handoff, markdown.as_deref(), path.as_deref())?;
        }
        Ok((count, shown, handoff))
    }

    fn stage_files(
        &self,
        share: &mut HomeShare,
        handoff: &mut HomeShareHandoff,
        markdown: Option<&str>,
        document: Option<&Path>,
    ) -> Result<(), String> {
        let words = self.words;
        let Some(text) = handoff.text.as_deref() else {
            return Err(words.get("home-share-no-links"));
        };
        if share.choice.way != Some(ReferenceFile) {
            share.preview = text
                .lines()
                .filter(|line| !line.is_empty())
                .take(3)
                .map(str::to_owned)
                .collect();
        }
        let stage = self.stage(document)?;
        let mut add = |label: String, filename: String, contents: &str| -> Result<(), String> {
            let path = stage.path().join(&filename);
            std::fs::write(&path, contents).map_err(|_| words.get("picker-native-request-failed"))?;
            self.remember_file(&path, contents.as_bytes());
            handoff.files.push(HomeShareFile {
                label,
                filename,
                path: path.to_string_lossy().into_owned(),
            });
            Ok(())
        };
        if let Some(entry) = share.formats.iter().find(|e| Some(e.format) == share.choice.format) {
            let filename = format!("{}.{}", entry.file.basename, entry.file.extension);
            let mut detail = format!("{filename} · {}", size(text.len() as u64));
            if let Some(what) = long_fields(entry.format, text) {
                detail = format!("{detail} · {}", words.with("home-share-includes", &[("what", what)]));
            }
            share.detail = Some(detail);
            add(entry.label.clone(), filename, text)?;
        } else {
            let stem = words.get("home-references-filename");
            if let Some(rtf) = &handoff.rtf {
                let (id, ext) = document::RICH_TEXT;
                add(words.get(id), format!("{stem}.{ext}"), rtf)?;
            }
            for entry in document::FORMATS {
                let content = match entry.kind {
                    HomeExportFormat::ReadingListText => Some(text),
                    HomeExportFormat::ReadingListHtml => handoff.html.as_deref(),
                    HomeExportFormat::ReadingListMarkdown => markdown,
                    _ => None,
                };
                if let Some(content) = content {
                    add(words.get(entry.label), format!("{stem}.{}", entry.extension), content)?;
                }
            }
        }
        self.cancel.check().map_err(|e| words.error(e))?;
        let _ = stage.keep();
        Ok(())
    }

    fn links(&self, items: &[ItemRef], out: &mut HomeShareHandoff, exclusions: &mut Vec<String>) -> Result<(), String> {
        let snapshot = self.engine.snapshot().map_err(|e| self.words.error(e))?;
        let mut links = vec![];
        let mut html = vec![];
        for item in items {
            let record = snapshot
                .get(item)
                .and_then(|row| row.object.as_record())
                .ok_or_else(|| self.words.get("home-report-changed"))?;
            if let Some(link) = crate::picker::session::palette::Links::share(record) {
                let mut escaped = String::new();
                crate::service::share::escape(&mut escaped, &link);
                html.push(format!("<a href=\"{escaped}\">{escaped}</a>"));
                links.push(link);
            } else {
                let title = references::record_title(&snapshot, item).unwrap_or_else(|| item.key.clone());
                exclusions.push(self.words.with("home-share-no-link", &[("title", &title)]));
            }
        }
        if !links.is_empty() {
            out.text = Some(links.join("\n"));
            out.html = Some(html.join("<br>"));
        }
        Ok(())
    }
}

/// Only the first entry is shown. What the others carry beyond a citation is said.
fn long_fields(format: HomeExportFormat, text: &str) -> Option<&'static str> {
    let has = |fields: [&str; 2]| fields.map(|field| text.contains(field));
    let found = match format {
        HomeExportFormat::Bibtex => has(["\n  abstract = ", "\n  keywords = "]),
        HomeExportFormat::CslJson => has(["\"abstract\":", "\"keyword\":"]),
        _ => [false; 2],
    };
    match found {
        [true, true] => Some("both"),
        [true, false] => Some("abstracts"),
        [false, true] => Some("keywords"),
        [false, false] => None,
    }
}

fn first_entry(format: HomeExportFormat, text: &str) -> &str {
    let separator = match format {
        HomeExportFormat::Bibtex => "\n@",
        HomeExportFormat::Ris => "\nTY  -",
        HomeExportFormat::Csv => return text.lines().nth(1).unwrap_or(text),
        HomeExportFormat::CslJson => {
            return serde_json::from_str::<Vec<&serde_json::value::RawValue>>(text)
                .ok()
                .and_then(|rows| rows.first().map(|row| row.get()))
                .unwrap_or(text);
        }
        _ => return text,
    };
    text.split_once(separator).map_or(text, |(first, _)| first)
}
