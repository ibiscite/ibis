//! The page field beside Cite, already filled when the page's number is known.
use super::*;

pub(super) struct Pages {
    pub(super) row: gtk::Box,
    entry: gtk::Entry,
    since: gtk::Button,
    /// What the field was filled with, and for which page and selection.
    filled: RefCell<(String, u32, Option<u64>)>,
}

impl Pages {
    pub(super) fn new() -> Self {
        let label = word("reader-printed-page");
        let entry = gtk::Entry::builder()
            .placeholder_text(&label)
            .max_length(128)
            .width_chars(10)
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
            let field = &reader.pages_field;
            field.entry.set_text(&field.since.label().unwrap_or_default());
        });
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_activate(move |_| {
            if let Some(reader) = weak.upgrade().filter(|reader| reader.cite.is_sensitive()) {
                reader.act(Action::Cite);
            }
        });
        let weak = Rc::downgrade(self);
        self.pages_field.entry.connect_changed(move |_| {
            if let Some(reader) = weak.upgrade() {
                reader.offer_since();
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
        let page = self.place.get().page;
        let selected = self
            .selection
            .value
            .borrow()
            .as_ref()
            .map(|selection| (selection.id, selection.pages.clone()));
        let (id, known) = match selected {
            Some((id, pages)) => (Some(id), pages),
            None => (None, self.page_meta().and_then(|meta| meta.label).unwrap_or_default()),
        };
        let before = self.pages_field.filled.replace((known.clone(), page, id));
        let entry = &self.pages_field.entry;
        if (before.1, before.2) != (page, id) || entry.text() == before.0 {
            entry.set_text(&known);
        }
        self.offer_since();
    }

    /// The pages from the last citation through this one.
    fn offer_since(&self) {
        let field = &self.pages_field;
        let through = if self.selection.value.borrow().is_some() {
            None
        } else {
            self.page_meta().and_then(|meta| meta.through)
        };
        let through = through.filter(|through| field.entry.text() != through.as_str());
        field.since.set_visible(through.is_some());
        if let Some(through) = through {
            field.since.set_label(&through);
            field
                .since
                .update_property(&[gtk::accessible::Property::Description(&word("preview-since-cited"))]);
        }
    }

    /// Left out, the core cites the number it has.
    pub(super) fn typed_pages(&self, action: Action) -> Option<String> {
        let text = self.pages_field.entry.text();
        let unread = self.selection.value.borrow().is_none() && self.page_meta().is_none();
        let filled = !text.is_empty() && text == self.pages_field.filled.borrow().0;
        (action.cites() && !unread && !filled).then(|| text.to_string())
    }

    pub(super) fn ask_pages(&self, problem: &str) {
        self.say(problem);
        self.pages_field.entry.grab_focus();
    }
}
