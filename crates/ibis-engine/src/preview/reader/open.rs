use super::*;

impl Readers {
    pub(super) fn open(&mut self, mut open: Open, cx: &mut Context<'_>) -> Result<Reply, EngineError> {
        static POOL: OnceLock<Option<PreviewPool>> = OnceLock::new();
        evidence::sweep(cx.settings);
        let Some(pool) = POOL.get_or_init(|| PreviewPool::new(std::env::current_exe().ok()?).ok()) else {
            return Err(unavailable());
        };
        let (mut target, title) = match open.target {
            // Only a file the person picked comes this way; a reference's own
            // file is asked for by its item and is never followed.
            Target::File { path } => {
                let path = PathBuf::from(path);
                let title = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
                (PreviewTarget::File(chosen::file(&path)?.into()), title)
            }
            Target::Quote { offer } => {
                if open.peek.is_some()
                    || open.handoff.is_some()
                    || open.library_file.is_some()
                    || open.words.is_some()
                    || open.printed.is_some()
                {
                    return Err(ErrorCode::BadInput.into());
                }
                let reply = ReplyTo::Open {
                    title: String::new(),
                    requested: None,
                    peek: None,
                    handoff: None,
                };
                if evidence::is_ticket(&offer) {
                    let (row, library_file) = evidence::claim(cx.settings, &offer)?;
                    let view = Screen {
                        // A visible picker may still be showing an earlier library
                        // revision. Reopen the chosen source without changing that picker.
                        explicit: Some(cx.engine.isolated()?),
                        evidence: true,
                        ..Screen::default()
                    };
                    let library = library_file
                        .map(PathBuf::from)
                        .map(crate::settings::LibrarySetting::Bibtex)
                        .or_else(|| cx.library.take());
                    let work = PreviewWork::OpenEvidence {
                        row,
                        library,
                        profile: cx.profile.take(),
                    };
                    return self.begin_open(pool, cx.engine, view, work, reply);
                }
                let owner = self.quote_owner.clone().ok_or(ErrorCode::NotFound)?;
                return owner.quotes.recover_lock().claim(&owner, &offer, |engine, location| {
                    let view = Screen {
                        explicit: Some(engine),
                        ..Screen::default()
                    };
                    self.begin_open(pool, cx.engine, view, PreviewWork::OpenLocation(location), reply)
                });
            }
            Target::Item { item, attachment } => (PreviewTarget::Item { item, attachment }, String::new()),
            Target::Key { key } => (
                PreviewTarget::Item {
                    item: ItemSelector::Key(key),
                    attachment: None,
                },
                String::new(),
            ),
        };
        let item = match &target {
            PreviewTarget::Item { item, .. } => Some(item.clone()),
            PreviewTarget::File(_) => None,
        };
        let (printed, words, handoff) = match (open.peek, open.handoff) {
            (Some(revision), handoff) => {
                let Some(ItemSelector::Id(id)) = &item else {
                    return Err(ErrorCode::BadInput.into());
                };
                if let Some(anchor) = handoff {
                    let peek = self.last_peek.as_ref().ok_or(ErrorCode::BadInput)?;
                    (None, None, Some(peek.handoff(&mut target, revision, &anchor)?))
                } else {
                    let picker = cx.picker.as_ref().ok_or(ErrorCode::BadInput)?;
                    picker.check_row(revision, id)?;
                    (open.printed, open.words, None)
                }
            }
            (None, Some(_)) => return Err(ErrorCode::BadInput.into()),
            (None, None) => (open.printed, open.words, None),
        };
        let (passage, similar) = match (&item, words) {
            (Some(ItemSelector::Id(id)), Some(words)) => {
                let shown = open.peek.and_then(|n| cx.picker.as_ref()?.passage(n, id, &words));
                target.locate_passage(shown, || cx.engine.passage(&words, id))
            }
            _ => (None, false),
        };
        let known = match &item {
            Some(ItemSelector::Id(id)) => Some(cx.engine.snapshot()?.get(id).is_some()),
            _ => None,
        };
        // The picker's own rows stay in the library it shows, whichever file
        // that was read from. Only another library is opened for the Reader.
        if cx.picker.is_some() && known == Some(true) {
            open.library_file = None;
        }
        // A reference can have been added since that library was read.
        let added_since = cx.loaded && known == Some(false) && open.peek.is_none() && open.library_file.is_none();
        let mut view = Screen {
            picker_opening: open.peek.and_then(|_| cx.picker.as_ref().map(|picker| picker.opening)),
            similar: similar || handoff.as_ref().is_some_and(|peek| peek.similar),
            ..Screen::default()
        };
        if item.is_none() {
            view.links = std::mem::take(&mut cx.links);
            if let Some(file) = open.library_file.take() {
                view.links.selection = Some(LibrarySelection::file(file.into()));
            }
        } else if added_since || open.peek.is_none() && open.library_file.is_some() {
            view.explicit = Some(cx.engine.isolated()?);
            view.until_picked = added_since;
        }
        // Peek already has the picker snapshot and must keep it.
        let library = if item.is_some() && open.peek.is_none() {
            open.library_file
                .map(PathBuf::from)
                .map(crate::settings::LibrarySetting::Bibtex)
                .or(cx.library.take().filter(|_| added_since || !cx.loaded))
        } else {
            None
        };
        let work = PreviewWork::OpenConfigured {
            target,
            printed: printed.clone(),
            quote: None,
            passage,
            library,
            profile: cx.profile.take(),
        };
        self.begin_open(
            pool,
            cx.engine,
            view,
            work,
            ReplyTo::Open {
                title,
                requested: printed,
                peek: open.peek,
                handoff,
            },
        )
    }

    fn begin_open(
        &mut self,
        pool: &PreviewPool,
        engine: &Engine,
        view: Screen,
        work: PreviewWork,
        reply: ReplyTo,
    ) -> Result<Reply, EngineError> {
        let session = self.session.get_or_insert_with(|| pool.session(engine));
        session.use_engine(view.explicit.as_ref().unwrap_or(engine));
        let handle = session.view().map_err(|_| unavailable())?;
        self.next += 1;
        let doc = self.next;
        self.views.insert(doc, (handle, view));
        let result = self.start(doc, work, reply);
        if result.is_err() {
            self.close(doc);
        }
        result
    }
}
