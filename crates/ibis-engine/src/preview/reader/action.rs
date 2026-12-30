use super::*;

impl Screen {
    pub(super) fn press(&mut self, act: &mut Act) -> Result<Reply, EngineError> {
        use Action::*;
        let page = self.place.ok_or(ErrorCode::NotFound)?.page;
        let linked = self.info.as_ref().is_some_and(|i| i.source.reference.is_some());
        let a = act.action;
        if act.screen != self.number || act.page.is_some_and(|p| p != page) {
            return Ok(Reply::Cancelled {});
        }
        if (act.preview == Some(true) || act.revision.is_some()) && (!matches!(a, Cite | Add) || !linked) {
            return Err(ErrorCode::BadInput.into());
        }
        act.page = Some(page);
        if matches!(a, Print | ReadPage | CiteThrough | Open | Zotero) {
            act.selection = None;
        }
        if a == Resume {
            if let Some(mut pending) = self.after_page.take() {
                if act.page != pending.page || act.selection != self.selection.as_ref().map(|s| s.id) {
                    return Err(ErrorCode::NotFound.into());
                }
                pending.pages = self.edit.take();
                *act = pending;
            } else {
                *act = self.after_link.take().filter(|_| linked).ok_or(ErrorCode::NotFound)?;
            }
        } else {
            if act.preview != Some(true) && !matches!(a, UseOriginal | CompareTranslation) {
                self.new_attempt();
            }
            let away = self
                .selection
                .as_ref()
                .is_some_and(|s| !(s.first..=s.last).contains(&page));
            if a != CiteThrough && !(away && (a == CiteSelection || a.quotes())) {
                act.pages.clone_from(&self.edit);
            }
        }
        if let Some(id) = act.selection {
            self.require_selection(id)?;
        }
        if (act.action.cites() && self.selection_unresolved)
            || (act.selection.is_none() && self.missing_selection(act.action))
        {
            return Ok(failed_action("pdf-selection-required"));
        }
        Ok(Reply::Empty {})
    }

    pub(super) fn export(
        &self,
        extension: &str,
        save: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    ) -> Result<Reply, EngineError> {
        let name = format!("Selection.{extension}");
        staged_file(crate::service::reading::stage_export(&name, save))
    }

    /// The link no longer holds, so the next Cite asks.
    pub(super) fn unlink(&mut self) -> EngineError {
        self.linked = None;
        self.in_zotero = false;
        if let Some(info) = &mut self.info {
            Arc::make_mut(info).source.reference = None;
        }
        links::changed()
    }

    #[cfg(test)]
    pub(super) fn act(&mut self, act: Act, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        match self.action(act, cx)? {
            link::Turn::Ready(reply) => Ok(reply),
            link::Turn::Work(task) => {
                match task.run(cx.engine, &Cancellation::default(), Instant::now() + OPEN_TIME, || None)? {
                    PreviewResult::Cited(reply, made) => Ok(self.cited(*reply, made, cx)),
                    PreviewResult::NoLink => Err(self.unlink()),
                    _ => unreachable!(),
                }
            }
        }
    }

    fn ask_page(&mut self, act: &Act, page: u32, problem: &str) -> Reply {
        if act.preview != Some(true) {
            if self
                .selection
                .as_ref()
                .is_some_and(|s| !(s.first..=s.last).contains(&page))
                && (act.action.quotes() || act.action == Action::CiteSelection)
            {
                self.edit = None;
            }
            self.number += 1;
            self.after_page = Some(Act {
                page: Some(page),
                ..act.clone()
            });
        }
        effect(Effect::Page {
            problem: word(problem, &[]),
        })
    }

    // Never use the page in view, the edited citation field or a page from the other PDF.
    fn parallel(&self, doc: &PreviewDocument, selected: &Selection, action: Action) -> Reply {
        let role = if action == Action::UseOriginal {
            "preview-original"
        } else {
            "preview-translation"
        };
        let file = doc.source.path.file_name().map(|name| name.to_string_lossy());
        let mut source = Vec::new();
        for part in [
            doc.source.title.as_deref(),
            doc.source.authors.as_deref(),
            doc.source.year.as_deref(),
            file.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if !part.trim().is_empty() && !source.contains(&part) {
                source.push(part);
            }
        }
        let pages = if selected.last == selected.first {
            selected.first.to_string()
        } else {
            format!("{}–{}", selected.first, selected.last)
        };
        let count = doc.pages.to_string();
        let page = match self.range(selected.first, selected.last) {
            Some(label) => word(
                "preview-page-indicator",
                &[("label", &label), ("page", &pages), ("count", &count)],
            ),
            None => word("preview-pdf-page", &[("page", &pages)]),
        };
        source.push(&page);
        let rects = selected.rects.iter().find(|p| p.page == selected.first);
        Reply::Parallel {
            value: contract::PreviewParallelPassage {
                revision: doc.revision.clone(),
                place: before(selected.first, rects.map_or(&[], |p| &p.rects)),
                source: format!("{} · {}", word(role, &[]), source.join(" · ")),
                text: selected.text.clone(),
            },
        }
    }

    pub(super) fn action(&mut self, act: Act, cx: &mut Context<'_>) -> Result<link::Turn, EngineError> {
        use Action::*;
        self.catch_up(cx);
        let ready = |reply| Ok(link::Turn::Ready(reply));
        if act.selection.is_none() && self.missing_selection(act.action) {
            return ready(failed_action("pdf-selection-required"));
        }
        let page = act.page.or_else(|| self.place.map(|p| p.page)).unwrap_or(1);
        let info = self.info.clone().ok_or(ErrorCode::NotFound)?;
        let engine = self.explicit.as_ref().unwrap_or(cx.engine);
        let selection = act
            .selection
            .map(|id| self.require_selection(id))
            .transpose()?
            // Return cites what is in view. A passage left behind has its own command.
            .filter(|s| !matches!(act.action, Cite | Add) || (s.first..=s.last).contains(&page));
        if selection.is_some() && matches!(act.action, Copy | Share) {
            self.authorize(cx.engine)?;
        }
        match act.action {
            ClearSelection | RestoreLink | LinkReference | Resume | Print | ReadPage => {
                return Err(ErrorCode::BadInput.into());
            }
            UseOriginal | CompareTranslation => {
                let Some(selected) = selection.filter(|s| !s.text.trim().is_empty()) else {
                    return ready(failed_action("pdf-selection-required"));
                };
                let current = self.authorize(cx.engine)?;
                if act.action == CompareTranslation {
                    let Some(original) = act.original else {
                        return ready(failed_action("preview-original-needed"));
                    };
                    if original == current.revision {
                        return ready(failed_action("preview-different-pdf"));
                    }
                }
                return ready(self.parallel(&current, selected, act.action));
            }
            Copy => {
                return ready(effect(Effect::Copy {
                    text: selection.ok_or(ErrorCode::BadInput)?.text.clone(),
                    html: None,
                    rtf: None,
                    notice: None,
                }));
            }
            Open | Share => {
                if matches!(act.action, Share)
                    && let Some(selection) = selection
                {
                    let text = selection.text.clone();
                    return if text.is_empty() {
                        ready(effect(Effect::None {}))
                    } else {
                        self.export("txt", |file| file.write_all(text.as_bytes()))
                            .map(link::Turn::Ready)
                    };
                }
                if matches!(act.action, Share) {
                    let copy = crate::service::reading::stage_share(engine, &info.source, &info.revision);
                    return staged_file(copy).map(link::Turn::Ready);
                }
                return ready(match std::fs::canonicalize(&info.source.path) {
                    Ok(path) => match url::Url::from_file_path(path) {
                        Ok(uri) => effect(Effect::Uri { uri: uri.into() }),
                        Err(_) => failed_action("preview-error-unavailable"),
                    },
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        failed_action("preview-error-missing")
                    }
                    Err(_) => failed_action("preview-error-unavailable"),
                });
            }
            Zotero => {
                let uri = match &self.linked {
                    Some(binding) => binding.zotero.clone(),
                    None => info
                        .source
                        .reference
                        .clone()
                        .and_then(|id| Links::reveal(engine, &id, &Cancellation::default())),
                };
                let Some(uri) = uri else {
                    self.in_zotero = false;
                    return ready(effect(Effect::None {}));
                };
                return ready(effect(Effect::Uri { uri }));
            }
            Cite | Add | CiteSelection | CiteThrough | CopyWithCitation | StartComparison | AddToComparison => {}
        }
        let item = info.source.reference.clone().ok_or(ErrorCode::BadInput)?;
        let (first, last) = selection.map_or((page, page), |selection| (selection.first, selection.last));
        let quotes = act.action.quotes();
        let typed = act.pages.as_deref().map(str::trim);
        let typed = match typed.filter(|typed| !typed.is_empty()) {
            None => typed.map(|_| None),
            Some(typed) => match read_field(LocatorTerm::Page, typed) {
                // A quotation is found again by its page, not by a chapter.
                Ok(pages) if !quotes || pages.term == LocatorTerm::Page => Some(Some(pages)),
                _ => return ready(self.ask_page(&act, page, "preview-page-not-citable")),
            },
        };
        // A rectangle, the auto-filled page field and a repeated press
        // are not confirmation of a passage. CiteThrough uses the current
        // page rather than the bounds of a text selection.
        if self.similar
            && (matches!(act.action, CiteThrough)
                || (selection.is_none_or(|s| s.text.trim().is_empty())
                    && !matches!((&act.action, &typed), (Cite | Add | CiteSelection, Some(None)))))
        {
            return ready(self.ask_page(&act, page, "preview-similar-passage"));
        }
        if typed.is_none() && selection.is_none() && self.unplaced == Some(page) {
            return ready(self.ask_page(&act, page, "preview-passage-unplaced"));
        }
        let learned = typed
            .iter()
            .flatten()
            .filter(|_| first == last)
            .find_map(|pages| Some((first, self.learned(first, pages)?)));
        let printed = |pages: String| Locator {
            term: LocatorTerm::Page,
            value: pages,
        };
        // Each further "through" keeps the start, so 2 through 5 and then 8
        // is 2 through 8. With nothing cited yet, this page is the start.
        let (start, locator) = if matches!(act.action, CiteThrough) {
            let from = self.cited_from.unwrap_or(page);
            (from, self.range_with(from, page, learned.as_ref()).map(printed))
        } else {
            let known = || self.range(first, last).map(printed);
            (first, typed.clone().unwrap_or_else(known))
        };
        // Only a person can say that a citation has no page, and a quotation needs one.
        let alone = matches!(act.action, Cite | Add | CiteSelection) && matches!(typed, Some(None));
        if locator.is_none() && !alone {
            return ready(self.ask_page(&act, page, "reader-printed-tip"));
        }
        self.authorize(cx.engine)?;
        let notice = typed
            .as_ref()
            .and_then(Option::as_ref)
            .filter(|pages| {
                pages.term == LocatorTerm::Page && (selection.is_some() || self.unplaced.is_some() || quotes)
            })
            .filter(|pages| self.unplaced == Some(page) || self.range(first, last).as_ref() != Some(&pages.value))
            .map(|_| word("preview-unverified", &[]));
        let mut made = Made {
            comparison: None,
            start: (!quotes).then_some(start),
            learned,
        };
        let next = if act.action == Add { Next::Search } else { Next::Deliver };
        // A reader opened from an earlier picker cannot add to its successor
        // or turn Add into a clipboard operation when the picker leaves.
        if !quotes
            && self
                .picker_opening
                .is_some_and(|opening| cx.picker.as_ref().is_none_or(|p| p.opening != opening))
        {
            return Err(ErrorCode::Cancelled.into());
        }
        if self.adds_to_picker
            && !quotes
            && let Some(picker) = &mut cx.picker
        {
            if act.preview == Some(true) || act.revision.is_some() {
                let (request, text) = picker.preview_citation(cx.engine, &item, locator.clone())?;
                if let Some(reply) = proposal(&act, &request, &text, true)? {
                    return ready(reply);
                }
            }
            check_snapshot(&info)?;
            picker.stage_preview(cx.engine, &item, locator, next)?;
            return ready(self.cited(effect(Effect::Added { next, notice }), made, cx));
        }
        // The picker closed after the window offered to add to it.
        if act.action == Add {
            return Err(ErrorCode::Cancelled.into());
        }
        let request = CitationRequest {
            // Library-wide warnings do not decide whether this reference rendered.
            strict: false,
            form: CitationForm::Normal,
            keep_order: false,
            output: if comparison::takes(act.action) {
                comparison::output()
            } else {
                cx.output.clone().unwrap_or_else(crate::outputs::usual)
            },
            items: vec![CitationItem {
                locator,
                expected_cite: info.source.cite.clone(),
                ..CitationItem::new(item)
            }],
            input_language: None,
            output_locale: cx.output_locale.clone(),
        };
        let mut quote = selection.filter(|_| quotes).map(|s| format!("“{}”", s.text.trim()));
        if comparison::takes(act.action) {
            made.comparison = Some((act.action, quote.take().ok_or(ErrorCode::BadInput)?));
        }
        if info.source.selected.is_none() {
            let binding = self.linked.clone().ok_or_else(links::changed)?;
            return Ok(link::Turn::Work(self.task(
                &info,
                cx.settings,
                link::Operation::Cite(Box::new(request), quote, binding, made, notice, Box::new(act)),
            )));
        }
        let reply = copy_citation(engine, &request, quote, notice, &act, &Cancellation::default())?;
        check_snapshot(&info)?;
        ready(self.cited(reply, made, cx))
    }
}

pub(super) fn cite_label(adds: bool) -> String {
    word(
        if adds {
            "preview-cite"
        } else {
            "picker-native-copy-citation"
        },
        &[],
    )
}

fn proposal(act: &Act, request: &CitationRequest, text: &str, adds: bool) -> Result<Option<Reply>, EngineError> {
    if act.preview != Some(true) && act.revision.is_none() {
        return Ok(None);
    }
    let bytes = serde_json::to_vec(&(act.doc, act.page, act.selection, adds, request, text))
        .map_err(|_| ErrorCode::Internal)?;
    let revision = Fingerprint::of_bytes(&bytes).as_str().to_owned();
    Ok(
        (act.preview == Some(true) || act.revision.as_ref() != Some(&revision)).then(|| Reply::Citation {
            label: cite_label(adds),
            revision,
            text: text.to_owned(),
            relabeled: vec![],
        }),
    )
}

pub(super) fn copy_citation(
    engine: &Engine,
    request: &CitationRequest,
    quote: Option<String>,
    notice: Option<String>,
    act: &Act,
    cancel: &Cancellation,
) -> Result<Reply, EngineError> {
    use ibis_core::contract::{CitationError, ItemOutcome, LossField};
    let cite = engine.cite(request, cancel)?;
    if let [ItemOutcome::Refused { error, .. }] = cite.outcomes.as_slice() {
        return Err(EngineError::citation(*error));
    }
    cite.copy_content(1).ok_or(ErrorCode::BadInput)?;
    if cite.losses.iter().any(|loss| loss.field == LossField::Locator) {
        return Err(EngineError::citation(CitationError::UnsupportedOutput));
    }
    if let Some(reply) = proposal(act, request, &cite.text, false)? {
        return Ok(reply);
    }
    if let Some(quote) = quote {
        let text = format!("{quote} {}", cite.text);
        let html = cite.html.map(|citation| format!("{} {citation}", escape_html(&quote)));
        let rtf = cite.rtf.and_then(|citation| quote_rtf(&quote, &citation));
        return Ok(effect(Effect::Copy {
            text,
            html,
            rtf,
            notice,
        }));
    }
    Ok(effect(Effect::Copy {
        notice,
        text: cite.text,
        html: cite.html,
        rtf: cite.rtf,
    }))
}

/// Whether a typed number is several pages: `12-15` and `xii-xv`, not `A-3`.
pub(super) fn spans(label: &str) -> bool {
    let kind = |side: &str| side.chars().next().map(char::is_numeric);
    label
        .split_once('-')
        .is_some_and(|(from, to)| kind(from).is_some() && kind(from) == kind(to))
}

fn staged_file(result: Result<PathBuf, EngineError>) -> Result<Reply, EngineError> {
    let path = match result {
        Ok(path) => path,
        Err(error) if error.reason == Some(ErrorReason::DestinationUnwritable) => {
            return Ok(failed_action("preview-error-share-space"));
        }
        Err(error) => return Err(error),
    };
    Ok(effect(Effect::File {
        name: path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(unavailable)?
            .into(),
        path: path.to_str().ok_or_else(unavailable)?.into(),
    }))
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br>")
}

fn quote_rtf(quote: &str, citation: &str) -> Option<String> {
    use std::fmt::Write;
    let (header, body) = citation.split_once("\\f0\n")?;
    let mut result = format!("{header}\\f0\n");
    for unit in quote.encode_utf16() {
        match unit {
            10 => result.push_str("\\line "),
            32..=126 => {
                let character = char::from(unit as u8);
                if matches!(character, '{' | '}' | '\\') {
                    result.push('\\');
                }
                result.push(character);
            }
            _ => write!(result, "\\u{}?", unit as i16).ok()?,
        }
    }
    result.push(' ');
    result.push_str(body);
    Some(result)
}
