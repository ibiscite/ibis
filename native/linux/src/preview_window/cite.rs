//! The page field beside Cite, already filled when the page's number is known.
use super::*;

pub(super) struct Pages {
    pub(super) row: gtk::Box,
    entry: gtk::Entry,
    since: gtk::Button,
    pub(super) prompt: Cell<Option<(u32, u64)>>,
    pub(super) submitting: Cell<bool>,
    /// What the field was filled with once the page loaded, and for which page and selection.
    filled: RefCell<(Option<String>, u32, Option<u64>)>,
}

impl Pages {
    pub(super) fn new() -> Self {
        let label = word("reader-printed-page");
        let entry = gtk::Entry::builder()
            .placeholder_text(&label)
            .max_length(128)
            .width_chars(6)
            .max_width_chars(10)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(&label)]);
        let since = gtk::Button::builder()
            .css_classes(["flat"])
            .tooltip_text(word("preview-since-cited"))
            .visible(false)
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_TIGHT);
        row.append(&since);
        row.append(&entry);
        Self {
            row,
            entry,
            since,
            prompt: Cell::default(),
            submitting: Cell::default(),
            filled: RefCell::default(),
        }
    }
}

impl Reader {
    pub(super) fn setup_pages(self: &Rc<Self>) {
        self.cite
            .bind_property("sensitive", &self.pages_field.row, "sensitive")
            .sync_create()
            .build();
        self.connect(self.pages_field.since.clone(), |reader| {
            let Some(doc) = reader.doc.get() else { return };
            // The pages on the button, whatever the field says.
            let page = Some(reader.place.get().page);
            reader.send_action(PreviewActRequest {
                page,
                ..PreviewActRequest::new(doc, Action::CiteThrough)
            });
        });
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(reader) = weak.upgrade() {
                reader.pages_field.prompt.set(None);
            }
        });
        self.pages_field.entry.add_controller(focus);
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_activate(move |_| {
            if let Some(reader) = weak.upgrade()
                && reader.cite.is_sensitive()
                && !reader.pages_field.submitting.get()
            {
                match reader.pages_field.prompt.take() {
                    Some(context) if context == reader.page_context() => reader.act(Action::Resume),
                    None => reader.act(Action::Cite),
                    _ => {}
                }
            }
        });
    }

    fn page_meta(&self) -> Option<PageMeta> {
        let flow = self.flow.borrow();
        let meta = flow.loaded.get(&self.place.get().page)?.meta.borrow().clone();
        Some(meta)
    }

    /// What a person types stays until the page or the selection changes.
    pub(super) fn fill_pages(&self) {
        let field = &self.pages_field;
        self.cite
            .set_sensitive(self.cite_enabled.get() && !self.selection.blocked());
        if self.selection.blocked() {
            field.entry.set_text("");
            field.filled.replace((None, self.place.get().page, None));
            field.since.set_visible(false);
            return;
        }
        let page = self.place.get().page;
        let meta = self.page_meta();
        let selection = self.selection.value.borrow();
        let id = selection.as_ref().map(|selection| selection.id);
        let known = match (&*selection, &meta) {
            (Some(selection), _) => Some(selection.pages.clone()),
            (None, meta) => meta.as_ref().map(|meta| meta.label.clone().unwrap_or_default()),
        };
        let text = known.clone().unwrap_or_default();
        let before = field.filled.replace((known, page, id));
        if (before.1, before.2) != (page, id) || field.entry.text() == before.0.unwrap_or_default() {
            field.entry.set_text(&text);
        }
        // The pages from the last citation through this one.
        let through = meta.and_then(|meta| meta.through).filter(|_| id.is_none());
        field.since.set_visible(through.is_some());
        if let Some(through) = through {
            field.since.set_label(&through);
            field
                .since
                .update_property(&[gtk::accessible::Property::Description(&word("preview-since-cited"))]);
        }
    }

    pub(super) fn page_field(&self) -> PreviewPageField {
        PreviewPageField {
            text: self.pages_field.entry.text().into(),
            filled: self.pages_field.filled.borrow().0.clone(),
        }
    }

    pub(super) fn page_context(&self) -> (u32, u64) {
        (self.place.get().page, self.selection.generation.get())
    }

    pub(super) fn ask_pages(&self, problem: &str, resume: bool, refill: bool) {
        self.pages_field.prompt.set(resume.then(|| self.page_context()));
        if refill {
            let filled = self.pages_field.filled.borrow();
            self.pages_field.entry.set_text(filled.0.as_deref().unwrap_or_default());
        }
        self.say(problem);
        self.pages_field.entry.grab_focus();
    }
}
