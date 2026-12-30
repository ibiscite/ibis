//! The page field beside Cite, already filled when the page's number is known.
use super::*;

pub(super) struct Pages {
    pub(super) row: adw::WrapBox,
    announced: RefCell<String>,
    entry: gtk::Entry,
    citation: gtk::Label,
    quotation: gtk::Button,
    secondary: gtk::Stack,
    turn: Cell<u64>,
    revision: RefCell<Option<String>>,
    /// Return while the live citation is formatting.
    pub(super) submit: Cell<bool>,
    pub(super) submitting: Cell<Option<(u64, u64)>>,
    /// Navigation and passage at the question, and whether the passage is off screen.
    prompt: Cell<Option<(u64, u64, bool)>>,
    pub(super) edited: Cell<bool>,
    filling: Cell<bool>,
    since: gtk::Button,
    /// What the field was filled with once the page loaded, and for which page and selection.
    filled: RefCell<(Option<String>, u32, Option<u64>)>,
}

impl Pages {
    pub(super) fn new(cite: &gtk::Button) -> Self {
        let label = word("reader-printed-page");
        let entry = gtk::Entry::builder()
            .placeholder_text(&label)
            .max_length(128)
            .width_chars(label.chars().count() as i32)
            .max_width_chars(16)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(&label)]);
        let since = gtk::Button::builder()
            .css_classes(["flat"])
            .tooltip_text(word("preview-since-cited"))
            .build();
        let quotation = gtk::Button::with_label(&word("preview-copy-with-citation"));
        quotation.add_css_class("flat");
        let secondary = gtk::Stack::new();
        secondary.add_named(&gtk::Box::new(gtk::Orientation::Horizontal, 0), Some("empty"));
        secondary.add_named(&quotation, Some("quote"));
        secondary.add_named(&since, Some("through"));
        let citation = gtk::Label::builder()
            .selectable(true)
            .width_chars(26)
            .max_width_chars(26)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let row = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_TIGHT)
            .wrap_policy(adw::WrapPolicy::Natural)
            .margin_start(design::GAP_SECTION)
            .margin_end(design::GAP_SECTION)
            .height_request(52)
            .visible(false)
            .build();
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        controls.set_valign(gtk::Align::Center);
        controls.append(&secondary);
        let label = gtk::Label::new(Some(&word("locator-page")));
        label.set_hexpand(true);
        label.set_xalign(1.0);
        controls.append(&label);
        controls.append(&entry);
        controls.append(cite);
        row.append(&citation);
        row.append(&controls);
        Self {
            row,
            citation,
            announced: RefCell::default(),
            secondary,
            quotation,
            turn: Cell::default(),
            revision: RefCell::default(),
            submit: Cell::default(),
            submitting: Cell::default(),
            prompt: Cell::default(),
            edited: Cell::default(),
            filling: Cell::default(),
            entry,
            since,
            filled: RefCell::default(),
        }
    }
}

impl Reader {
    pub(super) fn restore_fields(self: &Rc<Self>, old: &Reader) {
        if old.pages_field.edited.get() {
            let field = &self.pages_field;
            field.filled.replace((None, self.place.get().page, None));
            field.edited.set(true);
            field.entry.set_text(&old.pages_field.entry.text());
        }
        if old.find_bar.is_visible() {
            self.start_query(&old.find.text());
        }
    }

    pub(super) fn setup_pages(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_changed(move |_| {
            if let Some(reader) = weak.upgrade()
                && !reader.pages_field.filling.get()
            {
                reader.pages_field.edited.set(true);
                reader.refresh_citation();
            }
        });
        self.connect(self.pages_field.quotation.clone(), |reader| {
            reader.act(Action::CopyWithCitation)
        });
        self.connect(self.pages_field.since.clone(), |reader| {
            let Some(doc) = reader.doc.get() else { return };
            // The pages on the button, whatever the field says.
            let page = Some(reader.place.get().page);
            let params = PreviewActRequest {
                page,
                ..PreviewActRequest::new(doc, Action::CiteThrough)
            };
            let outcome = reader.selection.borrow_mut().press(params, Origin::Bar);
            reader.dispatch(outcome);
        });
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(reader) = weak.upgrade() {
                reader.dismiss_pages();
            }
        });
        self.pages_field.entry.add_controller(focus);
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_activate(move |_| {
            if let Some(reader) = weak.upgrade()
                && reader.doc.get().is_some()
                && reader.pages_field.submitting.get() != Some(reader.page_context())
            {
                match reader.pages_field.prompt.get() {
                    Some((page, turn, _)) if (page, turn) == reader.page_context() => reader.act(Action::Resume),
                    None => reader.act(Action::Cite),
                    _ => {
                        reader.dismiss_pages();
                    }
                }
            }
        });
    }

    pub(super) fn editing_page(&self) -> bool {
        self.pages_field
            .entry
            .state_flags()
            .contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    pub(super) fn page_meta(&self) -> Option<PageMeta> {
        let flow = self.flow.borrow();
        let meta = flow.loaded.get(&self.place.get().page)?.meta.borrow().clone();
        Some(meta)
    }

    /// What a person types stays until the page or the selection changes.
    pub(super) fn fill_pages(self: &Rc<Self>) {
        let field = &self.pages_field;
        let passage = self.selection.borrow();
        field.entry.set_editable(!passage.blocked());
        if passage.blocked() {
            field.filling.set(true);
            field.entry.set_text("");
            field.filling.set(false);
            field.edited.set(false);
            field.filled.replace((None, self.place.get().page, None));
            field.secondary.set_visible_child_name("empty");
            self.refresh_citation();
            return;
        }
        let page = self.place.get().page;
        let meta = self.page_meta();
        let selection = passage
            .value()
            .filter(|_| passage.on_page(page) || self.asking_passage());
        let id = selection.map(|selection| selection.id);
        let known = match (selection, &meta) {
            (Some(selection), _) => Some(selection.pages.clone()),
            (None, meta) => meta.as_ref().map(|meta| meta.label.clone().unwrap_or_default()),
        };
        let text = known.clone().unwrap_or_default();
        let before = field.filled.replace((known, page, id));
        let changed = (before.1, before.2) != (page, id);
        let refresh = changed || before.0 != field.filled.borrow().0;
        if changed {
            field.edited.set(false);
        }
        if !field.edited.get() && field.entry.text() != text {
            field.filling.set(true);
            field.entry.set_text(&text);
            field.filling.set(false);
        }
        if refresh {
            self.refresh_citation();
        }
        // The pages from the last citation through this one.
        let through = meta.and_then(|meta| meta.through).filter(|_| id.is_none());
        field
            .secondary
            .set_visible_child_name(if passage.value().is_some_and(|s| !s.text.is_empty()) {
                "quote"
            } else if through.is_some() {
                "through"
            } else {
                "empty"
            });
        if let Some(through) = through {
            field.since.set_label(&through);
            field
                .since
                .update_property(&[gtk::accessible::Property::Description(&word("preview-since-cited"))]);
        }
    }

    pub(super) fn refresh_citation(self: &Rc<Self>) {
        let field = &self.pages_field;
        let turn = field.turn.get() + 1;
        field.turn.set(turn);
        field.submit.set(false);
        field.revision.take();
        self.cite.set_sensitive(false);
        field.citation.set_text("");
        if self.selection.borrow().blocked() || self.asking_passage() {
            return;
        }
        if self.link.get_visible() {
            self.cite.set_label(&word("preview-cite"));
            self.cite.set_sensitive(self.doc.get().is_some());
            field.citation.set_text(&word("preview-unlinked"));
            return;
        }
        let Some(doc) = self.doc.get() else { return };
        let pages = self.page_field();
        if pages.filled.is_none() && pages.text.is_empty() {
            return;
        }
        let params = PreviewActRequest {
            page: Some(self.place.get().page),
            pages: Some(pages),
            selection: self.selection.borrow().value().map(|s| s.id),
            preview: Some(true),
            ..PreviewActRequest::new(doc, Action::Cite)
        };
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
            if let Some(reader) = weak.upgrade()
                && reader.pages_field.turn.get() == turn
                && reader.pages_field.citation.text().is_empty()
            {
                reader.pages_field.citation.set_text(&word("preview-loading"));
            }
        });
        let reader = self.clone();
        glib::spawn_future_local(async move {
            glib::timeout_future(std::time::Duration::from_millis(80)).await;
            let field = &reader.pages_field;
            let current = || reader.open.get() && field.turn.get() == turn && reader.doc.get() == Some(doc);
            let result = reader.client.request_preview_act(&params, current).await;
            if !current() {
                return;
            }
            match result {
                Ok(Reply::Citation { text, label, revision }) => {
                    field.citation.set_text(&text);
                    if *field.announced.borrow() != text {
                        field.citation.announce(&text, gtk::AccessibleAnnouncementPriority::Low);
                        field.announced.replace(text);
                    }
                    field.revision.replace(Some(revision));
                    reader.cite.set_label(&label);
                    reader.cite.set_sensitive(true);
                    if field.submit.take() {
                        reader.act(Action::Cite);
                    }
                }
                Ok(Reply::Effect {
                    value: Effect::Page { problem },
                    ..
                }) => {
                    field.citation.set_text(&problem);
                    if field.submit.take() || params.pages.is_some_and(|p| Some(p.text) != p.filled) {
                        field.entry.grab_focus();
                    }
                }
                Ok(Reply::Failure { message, .. }) => field.citation.set_text(&message),
                _ => field.citation.set_text(&word("picker-native-request-failed")),
            }
        });
    }

    pub(super) fn confirm_copy(&self) {
        let copied = word("preview-copied");
        let Some(label) = self.cite.label().filter(|label| label.as_str() != copied) else {
            return;
        };
        self.cite.set_width_request(self.cite.width());
        self.cite.set_label(&copied);
        self.cite.announce(&copied, gtk::AccessibleAnnouncementPriority::Medium);
        let button = self.cite.downgrade();
        glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            if let Some(button) = button.upgrade() {
                if button.label().as_deref() == Some(copied.as_str()) {
                    button.set_label(&label);
                }
                button.set_width_request(-1);
            }
        });
    }

    pub(super) fn citation_revision(&self) -> Option<String> {
        let revision = self.pages_field.revision.borrow().clone();
        if revision.is_none() {
            self.pages_field.submit.set(true);
            if !self.pages_field.citation.text().is_empty() {
                self.pages_field.entry.grab_focus();
            }
        }
        revision
    }

    pub(super) fn page_field(&self) -> PreviewPageField {
        PreviewPageField {
            text: self.pages_field.entry.text().into(),
            filled: if self.pages_field.edited.get() && !self.pages_field.entry.text().is_empty() {
                Some(String::new())
            } else {
                self.pages_field.filled.borrow().0.clone()
            },
        }
    }

    pub(super) fn page_context(&self) -> (u64, u64) {
        (self.page_revision.get(), self.selection.borrow().turn)
    }

    fn asking_passage(&self) -> bool {
        self.pages_field
            .prompt
            .get()
            .is_some_and(|(page, turn, passage)| passage && (page, turn) == self.page_context())
    }

    pub(super) fn dismiss_pages(self: &Rc<Self>) -> bool {
        let prompt = self.pages_field.prompt.take();
        if matches!(prompt, Some((_, _, true))) {
            self.fill_pages();
        }
        prompt.is_some()
    }

    pub(super) fn ask_pages(self: &Rc<Self>, problem: &str, resume: bool, passage: bool) {
        let (page, turn) = self.page_context();
        let elsewhere = passage && !self.selection.borrow().on_page(self.place.get().page);
        self.pages_field.prompt.set(resume.then_some((page, turn, elsewhere)));
        if elsewhere || !resume {
            self.pages_field.edited.set(false);
            self.fill_pages();
        }
        self.say(problem);
        self.pages_field.entry.grab_focus();
    }
}
