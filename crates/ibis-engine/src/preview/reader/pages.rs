use super::*;

/// What the reader says when it opened a page by its count.
pub(super) fn counted_page(printed: &str, page: u32) -> PreviewPageChoices {
    PreviewPageChoices {
        message: word(
            "preview-counted-page",
            &[("printed", printed), ("page", &page.to_string())],
        ),
        choices: vec![],
    }
}

impl Screen {
    /// Only numbers printed here or supplied for this exact page can enter a citation.
    pub(super) fn label(&self, page: u32) -> Option<String> {
        let stored = self.labels.as_ref().and_then(|labels| labels.get(page as usize - 1));
        stored
            .and_then(Clone::clone)
            .or_else(|| self.confirmed.get(&page).cloned())
    }

    /// An offset can help navigate, but skipped or unnumbered leaves make it unsafe to cite.
    pub(super) fn navigation_label(&self, page: u32) -> Option<String> {
        if let Some(label) = self.own_label(page) {
            return self.label(page).or_else(|| citable_label(label));
        }
        if self.labels.as_ref().is_some_and(|v| !v.is_empty()) || self.confirmed.contains_key(&page) {
            return self.label(page);
        }
        let number = i64::from(page) + i64::from(self.offset?);
        (1..=100_000).contains(&number).then(|| number.to_string())
    }

    /// The label the PDF itself gives `page`, whether or not a citation can carry it.
    fn own_label(&self, page: u32) -> Option<&str> {
        let listed = || self.shown.as_ref()?.get((page - 1) as usize)?.as_deref();
        self.pages
            .get(&page)
            .and_then(|info| info.label.as_deref())
            .or_else(listed)
    }

    /// Where a printed page number leads. A label on several pages names none
    /// for a citation, but a person can still choose among them.
    pub(super) fn go_to(&self, printed: &str, count: u32) -> PreviewGoTo {
        let printed = printed.trim();
        let wanted = printed.to_lowercase();
        // What the pages show, and the numbers a person gave or that count from them.
        let mut pages: BTreeSet<u32> = pages_shown(self.shown.as_deref().unwrap_or_default(), printed).collect();
        pages.extend((1..=count).filter(|page| {
            self.navigation_label(*page)
                .is_some_and(|label| label.to_lowercase() == wanted)
        }));
        let mut pages: Vec<u32> = pages.into_iter().collect();
        let message = match pages[..] {
            [page] => return PreviewGoTo::Page { page },
            [] => {
                pages.extend(printed.parse().ok().filter(|page| (1..=count).contains(page)));
                word("preview-no-printed-page", &[("page", printed)])
            }
            _ => word("preview-several-printed-pages", &[("page", printed)]),
        };
        let choices = pages.into_iter().map(|page| PreviewPageChoice {
            page,
            label: word("preview-go-to-pdf-page", &[("page", &page.to_string())]),
        });
        let value = PreviewPageChoices {
            message,
            choices: choices.collect(),
        };
        PreviewGoTo::Choose { value }
    }

    /// Keeps a page that was read. A label it shares changes how those pages show.
    pub(super) fn keep(&mut self, info: PageInfo) {
        if let Some(label) = &info.label {
            self.share(info.page, label);
        }
        self.pages.insert(info.page, info);
    }

    fn share(&mut self, page: u32, label: &str) {
        let pages = self.labeled.entry(label.to_owned()).or_default();
        self.renumbered |= pages.insert(page) && pages.len() > 1;
    }

    /// Keeps the number every page shows.
    pub(super) fn show(&mut self, labels: Vec<Option<String>>) {
        for (page, label) in (1..).zip(&labels) {
            if let Some(label) = label {
                self.share(page, label);
            }
        }
        self.shown = Some(labels);
    }

    /// Answers with a page, and keeps what the window now shows for it.
    pub(super) fn serve(&mut self, page: u32, count: u32, cx: &Context<'_>) -> Result<PreviewPageReply, EngineError> {
        self.update_destination(cx);
        let info = self.pages.get(&page).ok_or(ErrorCode::NotFound)?;
        let reply = self.page(info, count);
        self.served.insert(page, reply.clone());
        Ok(reply)
    }

    pub(super) fn page(&self, info: &PageInfo, count: u32) -> PreviewPageReply {
        let label = self.label(info.page);
        let page = info.page.to_string();
        let count = count.to_string();
        let args = [("page", page.as_str()), ("count", count.as_str())];
        let mut indicator = if let Some(label) = &label {
            word("preview-page-indicator", &[args[0], args[1], ("label", label)])
        } else if let Some(label) = &info.label {
            word("preview-page-uncitable", &[args[0], args[1], ("label", label)])
        } else {
            word("preview-page-unknown", &args)
        };
        let also = info.label.as_ref().and_then(|label| self.labeled.get(label));
        if let Some(other) = also.and_then(|pages| pages.iter().find(|other| **other != info.page)) {
            indicator.push_str(&word("preview-page-duplicate", &[("page", &other.to_string())]));
        }
        let description = match &label {
            None => String::new(),
            Some(label) if info.label.as_deref().and_then(citable_label).as_ref() == Some(label) => {
                word("preview-page-pdf-label", &[])
            }
            Some(_) => word("preview-page-confirmed-label", &[]),
        };
        PreviewPageReply {
            cite_label: cite_label(self.adds_to_picker),
            reader: self
                .info
                .as_ref()
                .and_then(|doc| doc.source.reader_page(&doc.revision, info.page, label.as_deref()))
                .map(Box::new),
            page: info.page,
            width: info.width,
            height: info.height,
            rotation: info.rotation,
            short: label.clone().unwrap_or_else(|| word("preview-pdf-page", &args[..1])),
            label,
            through: self
                .cited_from
                .filter(|start| *start != info.page)
                .and_then(|start| self.range(start, info.page))
                .map(|label| word("preview-cite-range", &[("label", &label)])),
            indicator,
            description,
        }
    }

    /// Keeps the place on this device, and the number a person read off `page`.
    pub(super) fn remember(&mut self, page: u32, printed: Option<String>, cx: &mut Context<'_>) {
        if self.similar && !self.place_confirmed {
            return;
        }
        if let Some(label) = &printed {
            self.offset = crate::picker::pdf_places::learned_offset(page, label).or(self.offset);
            self.confirmed.insert(page, label.clone());
            self.renumbered = true;
        }
        let (Some(info), Some(places)) = (&self.info, &cx.places) else {
            return;
        };
        let request = PickerPdfPlaceRequest {
            key: info.source.place_key(),
            page,
            printed: printed.map(|label| PickerPrintedPage { page, label }),
        };
        let labeled = self
            .pages
            .get(&page)
            .and_then(|p| p.label.as_deref())
            .and_then(citable_label)
            .is_some();
        let current = self.place.unwrap_or(PreviewPlace { page, y: 0 });
        let _ = places.remember_reader(&request, labeled, &info.revision, current);
    }

    /// The number a citation of `page` gives it. The PDF's own number stays.
    pub(super) fn learned(&self, page: u32, pages: &Locator) -> Option<String> {
        let own = self.labels.as_ref().map_or_else(
            || self.own_label(page).and_then(citable_label),
            |labels| labels.get((page - 1) as usize).cloned().flatten(),
        );
        citable_label(pages.value.trim())
            .filter(|label| own.is_none() && pages.term == LocatorTerm::Page && !spans(label))
            .filter(|label| self.label(page).as_ref() != Some(label))
    }

    /// Only a citation that was made changes a number, or is one to cite through from.
    pub(super) fn cited(&mut self, mut reply: Reply, made: Made, cx: &mut Context<'_>) -> Reply {
        let Reply::Effect { value, .. } = &mut reply else {
            return reply;
        };
        // A worker may finish after the user has moved on. Append only at delivery.
        if let Some((action, quote)) = made.comparison
            && let Effect::Copy { text, notice, .. } = value
        {
            let (text, copied) = comparison::with(action, &quote, text);
            let notice = Some(
                notice
                    .take()
                    .map_or_else(|| copied.clone(), |n| format!("{n} {copied}")),
            );
            *value = Effect::Copy {
                text,
                notice,
                html: None,
                rtf: None,
            };
        }
        self.unplaced = None;
        if let Some((page, label)) = made.learned {
            self.remember(page, Some(label), cx);
        }
        // Nothing continues from a page without a number.
        if let Some(start) = made.start {
            self.renumbered = true;
            self.cited_from = self.label(start).is_some().then_some(start);
        }
        reply
    }

    /// Sends every page the window shows with an old number or range, whatever changed it.
    pub(super) fn relabel(&mut self, mut reply: Reply) -> Reply {
        if let Reply::Effect { relabeled, .. } | Reply::Citation { relabeled, .. } = &mut reply
            && std::mem::take(&mut self.renumbered)
            && let Some(count) = self.info.as_ref().map(|info| info.pages)
        {
            for (page, then) in &self.served {
                let now = self.pages.get(page).map(|info| self.page(info, count));
                relabeled.extend(now.filter(|now| now != then));
            }
            self.served
                .extend(relabeled.iter().map(|page| (page.page, page.clone())));
        }
        reply
    }

    /// The printed pages from one page through another, in either order.
    pub(super) fn range(&self, one: u32, other: u32) -> Option<String> {
        self.range_with(one, other, None)
    }

    pub(super) fn range_with(&self, one: u32, other: u32, learned: Option<&(u32, String)>) -> Option<String> {
        let label = |page| match learned {
            Some((known, label)) if *known == page => Some(label.clone()),
            _ => self.label(page),
        };
        let first = label(one.min(other))?;
        if one == other {
            return Some(first);
        }
        Some(format!("{first}–{}", label(one.max(other))?))
    }
}
