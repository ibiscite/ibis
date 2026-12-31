use super::document::{export_output, export_text, style};
use super::*;
use HomeShareAs::*;
use ibis_core::contract::{
    CitationForm, ItemRef, OutputSpec,
    citation::{DisplayRun, Script},
};

/// This is only a suggestion. Publication must still refuse a race with a new file.
pub(super) fn free_path(
    folder: &Path,
    source: &Path,
    directory: bool,
    until: std::time::Instant,
) -> Option<std::path::PathBuf> {
    let name = Path::new(source.file_name()?);
    let mut path = folder.join(name);
    let stem = if directory {
        name.file_name()?
    } else {
        name.file_stem()?
    }
    .to_str()?;
    let suffix = &name.to_str()?[stem.len()..];
    for n in 2..=10_000 {
        if std::time::Instant::now() >= until {
            return None;
        }
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(path),
            Err(_) => return None,
            Ok(_) => path = folder.join(format!("{stem} ({n}){suffix}")),
        }
    }
    None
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
            styled: vec![],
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
        if !share.can_copy && way == Links {
            return Ok(HomeResult::Share { share });
        }
        if !share.can_copy || matches!(way, ReferenceFile | Pack) {
            share.main = HomeShareMain::Save;
        }
        share.handoff = Some(handoff);
        Ok(self.review(share))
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
            let of_document = matches!(
                source,
                HomePackSource::CheckedDocument { .. } | HomePackSource::Document { .. }
            );
            let pack = self.stage_pack(source, choice, saved)?;
            count = pack.references;
            shown = count;
            share.preview = pack.preview;
            share.exclusions = pack.exclusions;
            let label = words.get(if choice.folder {
                "home-pack-folder"
            } else {
                "home-pack-zip"
            });
            let bytes = std::fs::metadata(&pack.path)
                .ok()
                .filter(|m| m.is_file())
                .map_or(pack.bytes, |m| m.len());
            share.detail = Some(format!(
                "{label} · {} · {}",
                words.counted("home-share-file-count", &[("count", pack.files)]),
                size(bytes)
            ));
            if let Some(detail) = share.detail.as_mut().filter(|_| of_document) {
                detail.push('\n');
                detail.push_str(&words.get("home-share-pack-document"));
            }
            handoff.files.push(HomeShareFile {
                label,
                filename: pack.filename,
                path: pack.path,
            });
            handoff.sends = pack.sends;
            handoff.text = pack.text;
            handoff.html = pack.html;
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
                if handoff.text.is_none() {
                    // The choices stay, so another way can be picked at once.
                    share.preview = vec![words.get("home-share-no-links")];
                    share.exclusions.clear();
                    return Ok((count, 0, handoff));
                }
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
                    let runs = rendered.display.nodes.iter().flat_map(|node| &node.content);
                    share.styled = styled_lines(runs);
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
        stage
            .hand_off()
            .map_err(|_| words.get("picker-native-request-failed"))?;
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
            if let Some(link) = crate::picker::links::Links::share(record) {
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

// A Share card keeps the invocation fixed. Only the current job can publish
// bytes or consume a confirmation. Edits can overtake a slow preparation.
#[derive(Clone)]
pub(super) struct Screen {
    source: HomePackSource,
    base: u64,
    focus: String,
    draft: HomeShareChoice,
    styles: Arc<Vec<(String, String)>>,
    shown: Option<Arc<HomeShare>>,
    card: Option<HomeCard>,
    destination: usize,
}

impl Screen {
    pub(super) fn ready(&self) -> Option<&HomeShare> {
        self.shown.as_deref()
    }

    pub(super) fn preparing(&self) -> Option<HomeResult> {
        let mut card = self.card.clone()?;
        card.buttons.retain(|b| b.role == CardRole::Cancel);
        card.rows
            .retain(|r| r.choice.is_some() && r.id != "destination" || r.tick.is_some());
        card.focus = Some(self.focus.clone());
        Some(HomeResult::Card { card: Box::new(card) })
    }

    fn edit(&mut self, act: &CardAct) -> Option<()> {
        let shown = self.shown.as_ref()?;
        let row = match act {
            CardAct::Choose { row, option } => {
                match row.as_str() {
                    "ShareAs" => self.draft.way = Some(shown.ways.get(*option)?.way),
                    "ShareFormat" => self.draft.format = Some(shown.formats.get(*option)?.format),
                    "ShareStyle" if shown.has_style => {
                        self.draft.style = Some(self.styles.get(*option)?.0.clone()).filter(|id| !id.is_empty())
                    }
                    _ => return None,
                }
                row
            }
            CardAct::Set { row, on } if shown.choice.way == Some(Pack) => {
                match row.as_str() {
                    "pdfs" => self.draft.pdfs = *on,
                    "references" => self.draft.reference_files = *on,
                    "numbered" => self.draft.numbered = *on,
                    "folder" => self.draft.folder = *on,
                    _ => return None,
                }
                row
            }
            _ => return None,
        };
        self.destination = 0;
        self.focus = row.clone();
        Some(())
    }

    fn draw(&mut self, words: Words) -> Result<HomeResult, EngineError> {
        let share = self.ready().ok_or(ErrorCode::BadInput)?;
        let mut rows = vec![];
        let mut choice = |id: &str, label: String, options: Vec<String>, selected: Option<usize>| {
            rows.push(CardRow {
                id: id.into(),
                title: Some(label),
                choice: Some(CardChoice {
                    options,
                    selected: selected.unwrap_or_default(),
                }),
                ..Default::default()
            });
        };
        let current = &share.choice;
        choice(
            "ShareAs",
            words.get("home-share-as"),
            share.ways.iter().map(|w| w.label.clone()).collect(),
            share.ways.iter().position(|w| Some(w.way) == current.way),
        );
        if share.has_style {
            choice(
                "ShareStyle",
                words.get("intent-style"),
                self.styles.iter().map(|s| s.1.clone()).collect(),
                self.styles.iter().position(|s| Some(&s.0) == current.style.as_ref()),
            );
        }
        if !share.formats.is_empty() {
            choice(
                "ShareFormat",
                words.get("home-share-format"),
                share.formats.iter().map(|f| f.label.clone()).collect(),
                share.formats.iter().position(|f| Some(f.format) == current.format),
            );
        }
        if current.way == Some(Pack) {
            for (id, label, on) in [
                ("pdfs", words.get("home-share-pdfs"), current.pdfs),
                ("references", words.get("home-share-files"), current.reference_files),
                ("numbered", words.get("home-pack-numbered"), current.numbered),
                ("folder", words.get("home-share-folder"), current.folder),
            ] {
                rows.push(CardRow {
                    id: id.into(),
                    title: Some(label),
                    tick: Some(CardTick { on, enabled: true }),
                    ..Default::default()
                });
            }
        }
        rows.push(CardRow {
            id: "SharePreview".into(),
            preview: Some(CardPreview {
                first: share.exclusions.len(),
                entries: share.preview.len(),
                selectable: share.handoff.is_some(),
                monospaced: current.way == Some(ReferenceFile),
                styled: share.styled.clone(),
                urls: current.way == Some(Links),
                filename: share
                    .handoff
                    .as_ref()
                    .and_then(|h| h.files.first())
                    .map(|f| f.filename.clone()),
                folder: current.folder,
                cloud: current.way == Some(Pack),
                save: share.handoff.as_ref().filter(|h| !h.files.is_empty()).map(|_| {
                    if matches!(share.main, HomeShareMain::Save) {
                        CardRole::Main
                    } else {
                        CardRole::More
                    }
                }),
            }),
            // What is left out comes first: a long preview would push it out of sight.
            details: share
                .exclusions
                .iter()
                .chain(&share.preview)
                .chain(&share.more)
                .chain(&share.detail)
                .cloned()
                .collect(),
            ..Default::default()
        });
        let mut buttons = vec![card::button(CardRole::Cancel, words.get("home-cancel"), true)];
        if let Some(payload) = &share.handoff {
            let save = matches!(share.main, HomeShareMain::Save);
            buttons.push(card::button(
                CardRole::Main,
                if save {
                    words.get("preview-save-as")
                } else {
                    words.get("home-copy-pack")
                },
                if save {
                    !payload.files.is_empty()
                } else {
                    payload.text.is_some()
                },
            ));
            if !save && !payload.files.is_empty() {
                buttons.push(card::button(CardRole::More, words.get("preview-save-as"), true));
            }
            // The Linux dialog can show both auxiliary buttons alongside the
            // system chooser. More remains reserved for a reviewed upload.
            if save && payload.text.is_some() && cfg!(target_os = "linux") {
                buttons.push(card::button(CardRole::Back, words.get("home-copy-pack"), true));
            } else if cfg!(target_os = "macos") && save && share.can_copy && payload.sends.is_empty() {
                buttons.push(card::button(CardRole::More, words.get("home-copy-pack"), true));
            }
            if cfg!(target_os = "linux") && !payload.files.is_empty() {
                buttons.push(card::button(CardRole::Extra, words.get("home-open-with"), true));
            } else if !payload.files.is_empty() || payload.text.is_some() {
                buttons.push(card::button(CardRole::Extra, words.get("home-share-action"), true));
            }
            if let Some(offer) = payload.sends.get(self.destination) {
                rows.push(CardRow {
                    id: "destination".into(),
                    title: Some(words.get("home-share-to")),
                    choice: Some(CardChoice {
                        options: payload.sends.iter().map(|o| o.destination.clone()).collect(),
                        selected: self.destination,
                    }),
                    details: vec![offer.review.clone()],
                    ..Default::default()
                });
                if offer.confirmation.is_some() {
                    buttons.push(CardButton {
                        lost: Some(offer.unknown.clone()),
                        ..card::button(CardRole::More, offer.label.clone(), true)
                    });
                }
            }
        } else if share.acknowledge.is_none() {
            buttons.push(card::button(CardRole::Main, words.get("home-copy-pack"), false));
        } else {
            buttons.push(CardButton {
                explicit: true,
                ..card::button(CardRole::Main, words.get("home-share-continue"), true)
            });
        }
        let card = HomeCard {
            base: self.base,
            revision: offers::revision()?,
            heading: words.get("home-share-pack"),
            message: Some(share.scope.clone()),
            focus: Some(self.focus.clone()),
            rows,
            buttons,
        };
        self.card = Some(card.clone());
        Ok(HomeResult::Card { card: Box::new(card) })
    }
}

/// The first lines of a rendering that carry more than plain letters.
fn styled_lines<'a>(runs: impl Iterator<Item = &'a DisplayRun>) -> Vec<Vec<DisplayRun>> {
    let mut lines = vec![vec![]];
    for run in runs {
        for (at, text) in run.text.split('\n').enumerate() {
            if at > 0 {
                lines.push(vec![]);
            }
            if !text.is_empty()
                && let Some(line) = lines.last_mut()
            {
                line.push(DisplayRun {
                    text: text.into(),
                    ..run.clone()
                });
            }
        }
    }
    lines.retain(|line| !line.is_empty());
    lines.truncate(3);
    lines.retain(|line| {
        line.iter()
            .any(|run| run.italic || run.bold || run.small_caps || run.underline || run.script != Script::Normal)
    });
    lines
}

pub(super) fn begin(
    last: Option<&mut Job>,
    request: &mut HomeStartRequest,
    next: &mut Option<Screen>,
) -> Result<Option<HomeJobState>, EngineError> {
    use HomeWork::*;
    let bad = || EngineError::from(ErrorCode::BadInput);
    let screen = if let ShareCard { source, style, way } = &request.work {
        Screen {
            source: source.clone(),
            base: offers::revision()?,
            focus: "ShareAs".into(),
            draft: HomeShareChoice {
                way: *way,
                style: style.clone(),
                reference_files: *way == Some(Pack),
                ..Default::default()
            },
            styles: Default::default(),
            shown: None,
            card: None,
            destination: 0,
        }
    } else {
        let Some(job) = last.filter(|j| j.screen.is_some()) else {
            return Ok(None);
        };
        let Card { revision, act, .. } = &request.work else {
            return if matches!(request.work, Send { .. } | AcknowledgeShare { .. }) {
                Err(bad())
            } else {
                Ok(None)
            };
        };
        let Some(screen) = job.screen.as_mut() else {
            return Err(bad());
        };
        let Some(card) = &screen.card else { return Err(bad()) };
        if *revision != card.base && *revision != card.revision {
            // A document's inline card can still refresh or save to its own file.
            return if matches!(act, CardAct::Press { file: None, .. }) {
                Err(bad())
            } else {
                Ok(None)
            };
        }
        request.library_file = job.library_file.clone();
        if let CardAct::Choose { row, option } = act
            && row == "destination"
        {
            if job.state.running
                || !matches!(&job.state.result, Some(HomeResult::Card { .. }))
                || screen
                    .ready()
                    .and_then(|s| s.handoff.as_ref())
                    .and_then(|h| h.sends.get(*option))
                    .is_none()
            {
                return Err(bad());
            }
            screen.destination = *option;
            screen.focus = row.clone();
            Arc::make_mut(&mut job.state).result = Some(screen.draw(job.words)?);
            return Ok(Some((*job.state).clone()));
        }
        if let CardAct::Press { button, file: None } = act {
            if *revision != card.revision
                || job.state.running
                || !match &job.state.result {
                    Some(HomeResult::Card { card }) => card.revision == *revision,
                    Some(HomeResult::Report { report }) => {
                        report.card.as_ref().is_some_and(|c| c.revision == *revision)
                    }
                    _ => false,
                }
                || !card.buttons.iter().any(|b| b.role == *button && b.enabled)
            {
                return Err(bad());
            }
            let share = screen.ready().ok_or_else(bad)?;
            if let Some(revision) = share.acknowledge {
                if *button != CardRole::Main {
                    return Err(bad());
                }
                *next = Some(screen.clone());
                request.work = AcknowledgeShare { revision };
                return Ok(None);
            }
            let payload = share.handoff.as_ref().ok_or_else(bad)?;
            let action = match button {
                CardRole::Main if matches!(share.main, HomeShareMain::Copy) => CardDelivery::Copy,
                CardRole::Back => CardDelivery::Copy,
                CardRole::More if !payload.sends.is_empty() => {
                    let confirmation = payload
                        .sends
                        .get(screen.destination)
                        .and_then(|s| s.confirmation.clone())
                        .ok_or_else(bad)?;
                    let mut spent = screen.clone();
                    if let Some(shown) = &mut spent.shown
                        && let Some(handoff) = &mut Arc::make_mut(shown).handoff
                    {
                        handoff.sends.clear();
                    }
                    *next = Some(spent);
                    request.work = Send { confirmation };
                    return Ok(None);
                }
                CardRole::More if matches!(share.main, HomeShareMain::Save) && share.can_copy => CardDelivery::Copy,
                CardRole::Main | CardRole::More if share.choice.folder => CardDelivery::SaveFolder,
                CardRole::Main | CardRole::More => CardDelivery::Save,
                CardRole::Extra if share.choice.folder => CardDelivery::ShareFolder,
                CardRole::Extra if payload.text.is_none() || matches!(share.choice.way, Some(Pack | ReferenceFile)) => {
                    CardDelivery::ShareFiles
                }
                CardRole::Extra => CardDelivery::ShareText,
                _ => return Err(bad()),
            };
            let mut payload = payload.clone();
            payload.sends.clear();
            // The OpenURI portal takes one file, even for formatted text.
            if action == CardDelivery::ShareText && cfg!(target_os = "linux") {
                payload.files.truncate(1);
            } else if matches!(action, CardDelivery::Copy | CardDelivery::ShareText) {
                payload.files.clear();
            }
            job.released = payload.files.iter().map(|f| f.path.clone()).collect();
            let mut reply = (*job.state).clone();
            reply.result = Some(HomeResult::Delivery {
                action,
                title: share.scope.clone(),
                payload,
            });
            return Ok(Some(reply));
        }
        let mut screen = screen.clone();
        screen.edit(act).ok_or_else(bad)?;
        screen
    };
    request.work = PrepareShare {
        source: screen.source.clone(),
        choice: screen.draft.clone(),
    };
    *next = Some(screen);
    Ok(None)
}

impl Progress {
    pub(super) fn share_card(&self, result: Result<HomeResult, String>, words: Words) -> Result<HomeResult, String> {
        if let Ok(HomeResult::Report { mut report }) = result {
            // Keep the other handoffs available after the one-use send.
            self.update(|job, _| {
                if let Some(screen) = &mut job.screen
                    && let Ok(HomeResult::Card { card }) = screen.draw(words)
                {
                    report.card = Some(card);
                }
            });
            return Ok(HomeResult::Report { report });
        }
        let Ok(HomeResult::Share { share }) = result else {
            return result;
        };
        let mut screen = None;
        self.update(|job, _| screen = job.screen.clone());
        let Some(mut screen) = screen else {
            return Ok(HomeResult::Share { share });
        };
        if share.has_style && screen.styles.is_empty() {
            let options = settings::native::settings_catalogue(
                ibis_core::contract::settings::SettingsCatalogueRequest::Formats { query: None },
            )
            .map_err(|e| words.error(e))?
            .options;
            screen.styles = Arc::new(
                std::iter::once((String::new(), words.get("settings-format-default")))
                    .chain(options.into_iter().map(|s| (s.id, s.label)))
                    .collect(),
            );
        }
        // Rendering clears choices that do not apply to this way of sharing.
        // Keep the person's draft for when those controls reappear.
        screen.draft.way = share.choice.way;
        if share.has_style {
            screen.draft.style.clone_from(&share.choice.style);
        }
        if share.choice.format.is_some() {
            screen.draft.format = share.choice.format;
        }
        screen.shown = Some(Arc::new(share));
        let result = screen.draw(words).map_err(|e| words.error(e));
        self.update(|job, _| job.screen = Some(screen));
        result
    }
}

#[cfg(test)]
mod card_tests {
    use super::*;
    use crate::home::tests::Fixture;

    fn card(job: HomeJobState) -> Box<HomeCard> {
        let Some(HomeResult::Card { card }) = job.result else {
            panic!("{}", job.status)
        };
        card
    }

    #[test]
    fn no_app_can_prepare_release_or_send_past_the_card() {
        for work in [
            serde_json::json!({"action": "prepare-share", "source": {"source": "draft", "items": []}, "choice": {}}),
            serde_json::json!({"action": "send", "confirmation": "invented"}),
            serde_json::json!({"action": "acknowledge-share", "revision": 1}),
        ] {
            let refused = serde_json::from_value::<HomeWork>(work).err().unwrap().to_string();
            assert!(refused.contains("unknown variant"), "{refused}");
        }
    }

    #[test]
    fn a_press_on_the_card_releases_nothing_once_the_document_changed() {
        for edit in ["Read [@missing].", "Revised [@lantern2026] and [@missing].", ""] {
            let mut f = Fixture::new();
            let path = f.path("review.md");
            std::fs::write(&path, "Read [@lantern2026] and [@missing].").unwrap();
            let report = f.run(HomeWork::CheckDocumentLocal { path: path.clone() });
            assert!(report.result.is_some(), "{}", report.status);
            let review = card(f.run(HomeWork::ShareCard {
                source: HomePackSource::CheckedDocument { path: path.clone() },
                style: None,
                way: Some(HomeShareAs::Pack),
            }));
            if edit.is_empty() {
                std::fs::remove_file(&path).unwrap();
            } else {
                std::fs::write(&path, edit).unwrap();
            }
            let press = |revision| HomeWork::Card {
                revision,
                act: CardAct::Press {
                    button: CardRole::Main,
                    file: None,
                },
                typed: vec![],
            };
            let refused = f.run(press(review.revision));
            assert!(refused.status.contains("Check it again"), "{}", refused.status);
            assert!(
                !matches!(refused.result, Some(HomeResult::Delivery { .. })),
                "a changed document was handed over"
            );
            assert!(f.jobs.state.recover_lock().last.as_ref().unwrap().released.is_empty());
        }
    }

    #[test]
    fn share_card_withholds_the_pack_until_this_review_and_this_press() {
        let mut f = Fixture::new();
        let path = f.path("review.md");
        std::fs::write(&path, "Read [@lantern2026].").unwrap();
        let report = f.run(HomeWork::CheckDocumentLocal { path: path.clone() });
        assert!(
            matches!(report.result, Some(HomeResult::Report { .. })),
            "{}",
            report.status
        );
        let first = card(f.run(HomeWork::ShareCard {
            source: HomePackSource::CheckedDocument { path: path.clone() },
            style: None,
            way: None,
        }));
        let act = |act| HomeWork::Card {
            revision: first.base,
            act,
            typed: vec![],
        };
        let ways = first.rows[0].choice.as_ref().unwrap();
        let pack = card(f.run(act(CardAct::Choose {
            row: "ShareAs".into(),
            option: ways.options.len() - 1,
        })));
        let tick = |row: &str| {
            act(CardAct::Set {
                row: row.into(),
                on: true,
            })
        };
        let folder = card(f.run(tick("folder")));
        let review = card(f.run(tick("pdfs")));
        let preview = review.rows.iter().find_map(|row| row.preview.as_ref()).unwrap();
        assert!(!preview.selectable && preview.filename.is_none() && preview.save.is_none());
        assert!(review.buttons.iter().any(|b| b.role == CardRole::Main && b.explicit));
        assert!(
            review
                .rows
                .iter()
                .any(|r| r.id == "SharePreview" && r.details.iter().any(|d| d.contains("Lantern")))
        );
        assert!(
            review
                .buttons
                .iter()
                .all(|b| matches!(b.role, CardRole::Main | CardRole::Cancel))
        );
        let press = |revision| HomeWork::Card {
            revision,
            act: CardAct::Press {
                button: CardRole::Main,
                file: None,
            },
            typed: vec![],
        };
        let deliver = |f: &Fixture, revision| {
            let mut request = HomeStartRequest {
                language: Default::default(),
                library_file: None,
                basis: None,
                work: press(revision),
            };
            let mut state = f.jobs.state.recover_lock();
            begin(state.last.as_mut(), &mut request, &mut None)
        };
        for stale in [pack.revision, folder.revision] {
            assert!(deliver(&f, stale).is_err());
        }
        assert!(f.jobs.state.recover_lock().last.as_ref().unwrap().released.is_empty());
        let ready = card(f.run(press(review.revision)));
        assert!(deliver(&f, review.revision).is_err());
        let reply = deliver(&f, ready.revision).unwrap().unwrap();
        let Some(HomeResult::Delivery {
            action: CardDelivery::SaveFolder,
            payload,
            ..
        }) = reply.result
        else {
            panic!()
        };
        let file = &payload.files[0];
        let save = |destination: &str, auto: bool| {
            f.jobs.save_share(
                HomeSaveShareRequest {
                    language: Default::default(),
                    path: file.path.clone(),
                    folder: auto.then(|| f.path(destination)),
                    destination: (!auto).then(|| f.path(destination)),
                    replace: false,
                    library_file: None,
                },
                &Fixture::engine().unwrap(),
                Fixture::engine,
                &f.settings,
                std::time::Instant::now() + std::time::Duration::from_secs(30),
            )
        };
        assert!(save("shared", false).problem.is_none());
        assert!(save("shared", false).problem.is_some());
        let first = save("shared", true).filename.unwrap();
        let second = save("shared", true).filename.unwrap();
        assert_eq!(second, format!("{first} (2)"));
        assert!(Path::new(&f.path("shared")).join(first).is_dir());
        std::fs::write(Path::new(&file.path).join("extra"), b"not reviewed").unwrap();
        assert!(save("other", false).problem.is_some());
        assert!(!Path::new(&f.path("other")).exists());
    }
}
