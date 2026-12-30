use super::*;

impl Screen {
    pub(super) fn find_batch(
        &mut self,
        query: String,
        from: u32,
        end: u32,
        count: u32,
        recognize: bool,
        pages: Vec<(PageInfo, Option<PageText>)>,
    ) -> PreviewHits {
        let mut hits = Vec::new();
        let mut incomplete = None;
        let quotation = quotation(&query);
        let folded = quotation.is_none().then(|| PageWords::query(&query));
        let mut progress = self
            .find
            .take()
            .filter(|(last, progress)| last == &query && progress.coverage.pages == from)
            .map(|(_, progress)| progress)
            .unwrap_or_default();
        let coverage = &mut progress.coverage;
        // Inspect returns pages in order, omitting failed metadata. Count each
        // omission in its own slot so later page numbers stay right.
        let mut pages = pages.into_iter().peekable();
        for n in from + 1..=end {
            let Some((info, mut text)) = pages.next_if(|(info, _)| info.page == n) else {
                progress.previous = None;
                if self.scans.waiting.contains(&n) {
                    self.scans.unsearchable(n, recognize);
                }
                coverage.searchable(None, n, count, None);
                incomplete = Some(word("preview-find-incomplete", &[]));
                continue;
            };
            text = self.scans.known(n).or(text);
            let searchable = coverage.searchable(
                text.as_ref().map(|words| words.text.as_str()),
                n,
                count,
                info.label.as_deref(),
            );
            if searchable && self.scans.waiting.remove(&n) {
                self.scans
                    .read
                    .extend(text.as_ref().map(|words| (n, words.text.clone())));
            } else if !searchable && text.is_some() {
                self.scans.unsearchable(n, recognize);
            }
            if searchable {
                if let Some(original) = quotation {
                    let prior = progress.previous.as_ref().zip(self.pages.get(&(n - 1)));
                    if let Some(current) = &text
                        && let Some(reason) =
                            find_quotation(original, prior, (&info, current), &mut hits, &mut progress.approximate)
                    {
                        incomplete = Some(word(reason, &[]));
                    }
                    progress.previous = text;
                } else if let (Some(folded), Some(text)) = (&folded, &text) {
                    let first = hits.len();
                    find_page(folded, info.page, text, &mut hits);
                    if hits.len() > first {
                        let mark = self.page(&info, count).short;
                        for hit in &mut hits[first..] {
                            hit.snippet = format!("{mark} · {}", hit.snippet);
                        }
                    }
                }
            } else {
                progress.previous = None;
                let key = if count == 1 && text.is_some() {
                    "preview-no-text"
                } else {
                    "preview-find-incomplete"
                };
                incomplete = Some(word(key, &[]));
            }
            self.keep(info);
        }
        if end == count {
            hits.append(&mut progress.approximate);
        }
        coverage.matched |= !hits.is_empty() || !progress.approximate.is_empty();
        let notice = if coverage.pages != end {
            Some(word("preview-find-incomplete", &[]))
        } else if end == count {
            coverage.notice().or_else(|| {
                (!coverage.matched && quotation.is_some_and(|q| !q.is_empty())).then(|| word("quote-missing", &[]))
            })
        } else {
            self.find = Some((query, progress));
            None
        };
        PreviewHits {
            review: folded.is_none(),
            incomplete,
            hits,
            notice,
            scans: self.scans.offer().filter(|_| end == count),
            reading: self.scans.reading().filter(|_| recognize && end < count),
            searched_pages: end,
            done: end == count,
        }
    }
}
