use super::*;

impl Readers {
    // A continuation keeps the original job number on the wire.
    pub(super) fn dispatch(
        &mut self,
        doc: u64,
        turn: link::Turn,
        reply: ReplyTo,
        continuation: Option<u64>,
    ) -> Result<Reply, EngineError> {
        match turn {
            link::Turn::Ready(reply) => {
                let (_, view) = self.views.get_mut(&doc).ok_or(ErrorCode::NotFound)?;
                Ok(view.relabel(reply))
            }
            link::Turn::Work(task) => self.resume(doc, PreviewWork::Link(task), reply, continuation),
        }
    }

    /// Starts work that answers an earlier request under its own number.
    fn resume(
        &mut self,
        doc: u64,
        work: PreviewWork,
        reply: ReplyTo,
        continuation: Option<u64>,
    ) -> Result<Reply, EngineError> {
        let started = self.start(doc, work, reply)?;
        if let (Some(id), Reply::Started { job, .. }) = (continuation, &started) {
            let pending = self.pending.remove(job).ok_or_else(unavailable)?;
            self.pending.insert(id, pending);
            return Ok(Reply::Started {
                job: id,
                wait_seconds: None,
            });
        }
        Ok(started)
    }

    pub(super) fn start(&mut self, doc: u64, work: PreviewWork, reply: ReplyTo) -> Result<Reply, EngineError> {
        let (view, state) = self.views.get(&doc).ok_or(ErrorCode::NotFound)?;
        let attempt = match &reply {
            ReplyTo::Act(_) | ReplyTo::Cite | ReplyTo::ShareRegion(_) => Some(state.attempt),
            ReplyTo::Link(act) if act.action.cites() => Some(state.attempt),
            _ => None,
        };
        let ready = self.ready.clone();
        let wake = self.wake.clone().ok_or(ErrorCode::BadInput)?;
        let session = self.session.as_mut().ok_or_else(unavailable)?;
        // Join the worker, but keep completion and cancellation per request.
        let running = self
            .pending
            .values()
            .find(|p| p.doc == doc && matches!(p.reply, ReplyTo::Link(_)) && session.pending(p.job));
        let wait_seconds = jobs::wait_seconds(&work);
        let (id, job) = if matches!(reply, ReplyTo::Link(_))
            && let Some(p) = running
        {
            if matches!(&work, PreviewWork::Link(job) if job.restore_only()) {
                return Ok(Reply::Empty {});
            }
            if self.pending.len() >= jobs::MAX_JOBS {
                return Err(ErrorCode::ResourceLimit.into());
            }
            (session.next_id().map_err(|_| unavailable())?, p.job)
        } else {
            let job = session
                .start_notifying(*view, 1, work, move |id| {
                    ready.recover_lock().push(id);
                    wake();
                })
                .map_err(|_| unavailable())?;
            (job.id, job)
        };
        self.pending.insert(
            id,
            Pending {
                job,
                doc,
                reply,
                attempt,
            },
        );
        Ok(Reply::Started { job: id, wait_seconds })
    }

    pub(super) fn cancel_where(&mut self, doc: u64, stale: impl Fn(&ReplyTo) -> bool) {
        while let Some((&id, _)) = self.pending.iter().find(|(_, p)| p.doc == doc && stale(&p.reply)) {
            self.cancel(id);
        }
    }

    pub(super) fn cancel(&mut self, id: u64) {
        if let Some(pending) = self.pending.remove(&id) {
            self.cancelled.push(id);
            if !self.pending.values().any(|p| p.job == pending.job)
                && let Some(session) = &mut self.session
            {
                session.cancel(pending.job);
            }
            if matches!(pending.reply, ReplyTo::Open { .. }) {
                self.close(pending.doc);
            }
        } else if let Some(doc) = self
            .views
            .iter()
            .find_map(|(doc, (_, view))| (view.opening == id && id != 0).then_some(*doc))
        {
            self.close(doc);
        } else {
            self.prints.retain(|_, (lease, _)| *lease != id);
            for (_, view) in self.views.values_mut() {
                if view.leases.remove(&id).is_some() {
                    break;
                }
            }
        }
    }

    pub(super) fn close(&mut self, doc: u64) {
        if let Some((view, _)) = self.views.remove(&doc) {
            if let Some(session) = &mut self.session {
                session.close(view);
            }
            self.pending.retain(|id, pending| {
                if pending.doc == doc {
                    self.cancelled.push(*id);
                    false
                } else {
                    true
                }
            });
        }
    }

    pub(crate) fn subscribe(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = Some(wake);
    }

    pub(crate) fn ready(&mut self) -> Vec<u64> {
        let mut jobs = std::mem::take(&mut self.cancelled);
        for worker in std::mem::take(&mut *self.ready.recover_lock()) {
            jobs.extend(
                self.pending
                    .iter()
                    .filter_map(|(&id, p)| (p.job.id == worker).then_some(id)),
            );
        }
        jobs
    }

    pub(crate) fn finish(&mut self, id: u64, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        let Some(pending) = self.pending.remove(&id) else {
            return Ok(Reply::Cancelled {});
        };
        let session = self.session.as_mut().ok_or_else(unavailable)?;
        let mut tried = Tried::default();
        let mut result = if matches!(pending.reply, ReplyTo::Link(_)) && !session.pending(pending.job) {
            Ok(PreviewResult::NoLink)
        } else {
            session.finish(pending.job).and_then(|reply| {
                tried = reply.tried;
                reply.result
            })
        };
        // A scan that takes too long is named at the end. The search goes on with the next page.
        if matches!(pending.reply, ReplyTo::Find(_, _, true))
            && matches!(result, Err(PreviewError::Renderer(RenderError::Timeout)))
        {
            result = Ok(PreviewResult::Inspected(Vec::new()));
        }
        if let (ReplyTo::Open { peek, handoff, .. }, Ok(PreviewResult::Opened(info))) = (&pending.reply, &result) {
            let source = &info.source;
            if handoff.as_ref().is_some_and(|p| p.anchor.revision != info.revision) {
                result = Err(PreviewError::Stale);
            } else if handoff.is_none()
                && peek.is_some_and(|revision| {
                    !source
                        .reference
                        .as_ref()
                        .zip(cx.picker.as_ref())
                        .is_some_and(|(item, picker)| picker.check_row(revision, item).is_ok())
                })
            {
                self.close(pending.doc);
                return Ok(Reply::Cancelled {});
            }
        }
        let (_, view) = self.views.get_mut(&pending.doc).ok_or(ErrorCode::NotFound)?;
        if matches!(pending.reply, ReplyTo::Find(question, ..) if view.search.more != Some(question)) {
            return Ok(Reply::Cancelled {});
        }
        if let ReplyTo::ShareRegion(id) = pending.reply {
            view.require_selection(id)?;
            view.authorize(cx.engine)?;
        }
        if pending.attempt.is_some_and(|attempt| attempt != view.attempt) {
            return Ok(Reply::Cancelled {});
        }
        if let Err(error) = result {
            let word = match (&pending.reply, error) {
                (ReplyTo::ReadPage, PreviewError::Renderer(RenderError::Timeout)) => "preview-reading-slow",
                (ReplyTo::Open { .. }, error) if view.evidence && unmatched(&error) => "preview-error-evidence",
                (_, error) => failure(error),
            };
            return match pending.reply {
                ReplyTo::Open { title, .. } => {
                    self.close(pending.doc);
                    Ok(Reply::Failure {
                        title: tried.title.take().unwrap_or(title),
                        message: self::word(word, &[]),
                        no_pdf: word == "preview-error-no-pdf",
                        recovery: recovery(tried, word),
                        retry: matches!(word, "preview-error-slow" | "preview-error-unavailable"),
                    })
                }
                _ => Ok(failed_action(word)),
            };
        }
        let result = result.map_err(|_| unavailable())?;
        match (pending.reply, result) {
            (
                ReplyTo::Open {
                    requested,
                    peek,
                    handoff,
                    ..
                },
                PreviewResult::Opened(info),
            ) => {
                let source = &info.source;
                let remembered = cx
                    .places
                    .as_ref()
                    .and_then(|places| places.reader_place(&source.place_key(), &info.revision));
                view.offset = remembered.and_then(|(_, offset)| offset);
                if let Some(labels) = info.shown.clone() {
                    view.show(labels);
                }
                if let Some((page, label)) = info.counted.clone() {
                    view.confirmed.insert(page, label);
                }
                let (named, choose) = match requested.filter(|_| info.at.is_none() && info.hit.is_none()) {
                    Some(printed) => match view.go_to(&printed, info.pages) {
                        PreviewGoTo::Page { page } => (Some(page), None),
                        // No page carries the number, as when it is only in the text: the page at that
                        // count opens, and the reader says so.
                        PreviewGoTo::Choose { value } => match value.choices[..] {
                            [PreviewPageChoice { page, .. }] => (Some(page), Some(pages::counted_page(&printed, page))),
                            _ => (None, Some(value)),
                        },
                    },
                    None => (info.at, None),
                };
                let remembered_place = remembered
                    .map(|(place, _)| place)
                    .filter(|place| (1..=info.pages).contains(&place.page));
                let at = named
                    .map(|page| PreviewPlace { page, y: 0 })
                    .or(remembered_place)
                    .unwrap_or(PreviewPlace { page: 1, y: 0 });
                let expanded = handoff.is_some();
                let (anchor, sought) = handoff.map(|peek| (peek.anchor, peek.sought)).unwrap_or_else(|| {
                    let anchor = PreviewAnchor {
                        revision: info.revision.clone(),
                        place: info.hit.as_ref().map_or(at, |hit| hit.place),
                        // What a search found is not a quotation someone kept.
                        quote: info
                            .hit
                            .as_ref()
                            .filter(|hit| info.sought.is_none() && hit.rects.is_empty())
                            .map(|hit| hit.snippet.clone()),
                        hit: info.hit.clone(),
                    };
                    (anchor, info.sought)
                });
                if let (Some(picker), Some(item)) = (peek.filter(|_| !expanded), &source.reference) {
                    self.last_peek = Some(IssuedAnchor {
                        item: item.clone(),
                        attachment: source.selected.clone(),
                        picker,
                        anchor: anchor.clone(),
                        sought,
                        similar: view.similar,
                    });
                }
                view.place = Some(anchor.place);
                // A window opened from Peek already says so beside its page field.
                view.unplaced = sought
                    .filter(|sought| sought.pages == 0 && !expanded)
                    .map(|_| anchor.place.page);
                if let Ok(first) = &info.first {
                    view.keep(first.clone());
                }
                let engine = view.explicit.as_ref().unwrap_or(cx.engine);
                view.in_zotero = source
                    .reference
                    .as_ref()
                    .is_some_and(|id| Links::reveal(engine, id, &Cancellation::default()).is_some());
                view.info = Some(info.clone());
                view.update_destination(cx);
                let reply = Reply::Open {
                    value: Box::new(Opened {
                        doc: pending.doc,
                        identity: source.identity.clone(),
                        // An open window goes to the found words with this document, not its own.
                        handle_key: match sought {
                            Some(_) => Fingerprint::of_bytes(format!("sought {}", pending.doc).as_bytes()),
                            None => source.handle_key(&info.revision, view.links.key().as_ref()),
                        },
                        title: source.title.clone().unwrap_or_else(|| word("preview-window", &[])),
                        authors: source.authors.clone(),
                        year: source.year.clone(),
                        reference: source.reference.clone(),
                        link_label: source.reference.is_none().then(|| word("preview-link", &[])),
                        pages: info.pages,
                        first: info
                            .first
                            .as_ref()
                            .ok()
                            .and_then(|p| view.serve(p.page, info.pages, cx).ok()),
                        anchor,
                        peek_open_label: peek.map(|_| word("preview-open", &[])),
                        choose,
                        passage: if view.similar {
                            Some(word("preview-similar-passage", &[]))
                        } else {
                            sought.and_then(passage_notice)
                        },
                    }),
                };
                view.opening = id;
                Ok(reply)
            }
            (ReplyTo::Page, PreviewResult::Page(info)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                let page = info.page;
                view.keep(info);
                view.serve(page, count, cx).map(|value| Reply::Page { value })
            }
            (ReplyTo::Text, PreviewResult::Text(text)) => Ok(Reply::Text { value: text }),
            (ReplyTo::Tile, PreviewResult::Tile(tile)) => {
                // Leases are short-lived and independently released by a decoder.
                if view.leases.len() >= 32 {
                    return Err(ErrorCode::ResourceLimit.into());
                }
                let clip = tile.clip;
                let result = Reply::Tile {
                    value: PreviewTile {
                        path: tile.path().to_str().ok_or_else(unavailable)?.into(),
                        x: clip.x,
                        y: clip.y,
                        width: clip.width,
                        height: clip.height,
                        lease: id,
                    },
                };
                view.leases.insert(id, tile);
                Ok(result)
            }
            (ReplyTo::ShareRegion(_), PreviewResult::Tile(tile)) => {
                view.export("bmp", |file| write_bitmap(file, &tile))
            }
            (ReplyTo::Outline, PreviewResult::Contents { entries, inferred }) => Ok(Reply::Outline {
                value: PreviewOutline { entries, inferred },
            }),
            (ReplyTo::Highlights, PreviewResult::Highlights(rows)) => {
                self.update(pending.doc, Event::Marks(rows.into_iter().map(highlight).collect()), cx)
            }
            (ReplyTo::Find(_, end, _), PreviewResult::Inspected(pages)) => {
                self.update(pending.doc, Event::Found(end, pages), cx)
            }
            (ReplyTo::Select(select), PreviewResult::Inspected(pages)) => {
                view.authorize(cx.engine)?;
                self.update(pending.doc, Event::Selected(id, select, pages), cx)
            }
            (ReplyTo::ReadPage, PreviewResult::Reading(page, words, scan)) => {
                view.authorize(cx.engine)?;
                let scanned = words.is_none();
                let text = words.as_ref().map(|w| w.text.clone()).unwrap_or(scan);
                view.keep(page);
                Ok(effect(Effect::PageText { text, scanned }))
            }
            (ReplyTo::Print, PreviewResult::Print(file)) => {
                view.authorize(cx.engine)?;
                if self.prints.contains_key(&pending.doc) {
                    return Err(ErrorCode::ResourceLimit.into());
                }
                let path = file
                    .path()
                    .join(super::super::PRINT_FILE)
                    .to_str()
                    .ok_or_else(unavailable)?
                    .into();
                self.prints.insert(pending.doc, (id, file));
                Ok(effect(Effect::Print { path, lease: id }))
            }
            (ReplyTo::Cite, PreviewResult::Cited(reply, made)) => {
                view.authorize(cx.engine)?;
                let reply = view.cited(*reply, made, cx);
                Ok(view.relabel(reply))
            }
            (ReplyTo::Cite, PreviewResult::NoLink) => Err(view.unlink()),
            (ReplyTo::Change, result) => view.finish_link(pending.doc, cx, result),
            (ReplyTo::Link(act), result) => {
                let reply = view.finish_link(pending.doc, cx, result)?;
                // Only the last waiter presents the dialog.
                if matches!(reply, Reply::Link { .. }) && self.pending.values().any(|p| p.job == pending.job) {
                    return Ok(Reply::Cancelled {});
                }
                if matches!(reply, Reply::Link { .. }) {
                    view.after_link = act.action.cites().then_some(act);
                    return Ok(reply);
                }
                if matches!(reply, Reply::Empty {}) && !matches!(act.action, Action::RestoreLink) {
                    // Restore skipped the library and PDF because there was no saved link.
                    let task = view.task(
                        view.info.as_ref().ok_or(ErrorCode::NotFound)?,
                        cx.settings,
                        link::Operation::Prepare { restore_only: false },
                    );
                    return self.dispatch(pending.doc, link::Turn::Work(task), ReplyTo::Link(act), Some(id));
                }
                if matches!(reply, Reply::Linked { .. }) && act.action.cites() {
                    if view.labels.is_none() {
                        let pages = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                        return self.resume(pending.doc, PreviewWork::Labels(pages), ReplyTo::Act(act), Some(id));
                    }
                    let reply = ReplyTo::Cite;
                    let turn = view.action(act, cx)?;
                    return self.dispatch(pending.doc, turn, reply, Some(id));
                }
                Ok(reply)
            }
            (ReplyTo::GoTo(printed), PreviewResult::Shown(labels)) => {
                let count = view.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
                view.show(labels);
                Ok(Reply::GoTo {
                    value: view.go_to(&printed, count),
                })
            }
            (ReplyTo::Act(act), PreviewResult::Labels(labels)) => {
                view.labels = Some(labels);
                view.renumbered = true;
                let reply = ReplyTo::Cite;
                let turn = view.action(act, cx)?;
                self.dispatch(pending.doc, turn, reply, Some(id))
            }
            _ => Err(ErrorCode::Internal.into()),
        }
    }
}
