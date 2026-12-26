//! The page field beside Cite, already filled when the page's number is known.
use super::*;

pub(super) struct Pages {
    pub(super) row: gtk::Box,
    entry: gtk::Entry,
    since: gtk::Button,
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
            let params = PreviewActRequest {
                page,
                ..PreviewActRequest::new(doc, Action::CiteThrough)
            };
            let outcome = reader.selection.borrow_mut().press(params, Origin::Bar);
            reader.dispatch(outcome);
        });
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_activate(move |_| {
            if let Some(reader) = weak.upgrade().filter(|reader| reader.cite.is_sensitive()) {
                reader.act(Action::Cite);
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
        self.cite.set_sensitive(self.cite_enabled.get());
        let passage = self.selection.borrow();
        field.entry.set_editable(!passage.blocked());
        if passage.blocked() {
            field.entry.set_text("");
            field.filled.replace((None, self.place.get().page, None));
            field.since.set_visible(false);
            return;
        }
        let page = self.place.get().page;
        let meta = self.page_meta();
        let selection = passage.value().filter(|_| passage.on_page(page));
        let id = selection.map(|selection| selection.id);
        let known = match (selection, &meta) {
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

    pub(super) fn ask_pages(&self, problem: &str) {
        self.say(problem);
        self.pages_field.entry.grab_focus();
    }
}
