//! Peek beside the results, and the window that shows a PDF.

use super::*;
use ibis_core::contract::preview::PreviewNext;

impl Picker {
    pub(crate) fn preview_client(self: &Rc<Self>) -> preview_client::Client {
        let id = self.process.borrow().as_ref().map(Process::id);
        let picker = Rc::downgrade(self);
        let owner = picker.clone();
        preview_client::Client::new(
            id,
            move || {
                owner.upgrade().is_some_and(|picker| {
                    !picker.closed.get() && id.is_some() && picker.process.borrow().as_ref().map(Process::id) == id
                })
            },
            move |method, params| {
                let picker = picker.clone();
                Box::pin(async move {
                    let picker = picker
                        .upgrade()
                        .filter(|picker| !picker.closed.get())
                        .ok_or(io::ErrorKind::BrokenPipe)?;
                    let (answer, reply) = tokio::sync::oneshot::channel();
                    picker.enqueue(Input::PreviewTurn(
                        id.ok_or(io::ErrorKind::BrokenPipe)?,
                        method,
                        params,
                        answer,
                    ));
                    drop(picker);
                    reply.await.map_err(|_| io::ErrorKind::BrokenPipe)?
                })
            },
        )
    }

    /// The PDF window put a citation here. It goes into the writing at once, or Search waits for the next.
    pub(super) fn preview_added(self: &Rc<Self>, next: PreviewNext) {
        self.enqueue(Input::Edit(PickerIntent::Preview));
        if next == PreviewNext::Deliver {
            self.enqueue(Input::Return);
        }
        if let Some(window) = self.search.root().and_downcast::<gtk::Window>()
            && window.is_visible()
        {
            window.present();
            self.search.grab_focus_without_selecting();
        }
    }

    pub(super) fn open_preview(self: &Rc<Self>, item: &ItemRef, location: preview_window::Location) {
        let Some(app) = self
            .search
            .root()
            .and_downcast::<gtk::Window>()
            .and_then(|window| window.application())
            .and_downcast::<adw::Application>()
        else {
            return;
        };
        let picker = Rc::downgrade(self);
        preview_window::open(
            &app,
            self.preview_client(),
            preview_client::item_target(item),
            self.library_file.borrow().clone(),
            location,
            move |next| {
                if let Some(picker) = picker.upgrade() {
                    picker.preview_added(next);
                }
            },
        );
    }

    pub(super) fn toggle_peek(self: &Rc<Self>) {
        if !self.close_peek() && self.peek_target.borrow().is_some() {
            self.peek_enabled.set(true);
            self.show_peek();
        }
    }

    pub(super) fn close_peek(&self) -> bool {
        self.peek_enabled.set(false);
        let closed = self.hide_peek();
        if closed {
            self.search.grab_focus_without_selecting();
        }
        closed
    }

    pub(super) fn hide_peek(&self) -> bool {
        if self.peek.take().is_none() {
            return false;
        }
        self.peek_section.take();
        self.peek_revision.set(None);
        self.peek_pane.set_visible(false);
        self.peek_pane.set_child(gtk::Widget::NONE);
        self.fit_frame();
        true
    }

    pub(super) fn show_peek(self: &Rc<Self>) {
        if self.format.is_open() || self.details_open.borrow().is_some() {
            self.hide_peek();
            return;
        }
        let Some(row) = self.peek_target.borrow().clone() else {
            self.hide_peek();
            return;
        };
        let revision = self.revision.get();
        if self.peek.borrow().as_ref() == Some(&row.id) && self.peek_revision.get() == Some(revision) {
            return;
        }
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .margin_top(design::GAP_GROUP)
            .margin_bottom(design::GAP_GROUP)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();
        card.append(&line(&row.kind_label, &["caption", "dim-label"]));
        card.append(&line(&row.title, &["heading"]));
        if !row.authors.is_empty() {
            card.append(&line(&row.authors.join(", "), &[]));
        }
        let source = [row.journal.as_deref(), row.year.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ");
        if !source.is_empty() {
            card.append(&line(&source, &["dim-label"]));
        }
        if let Some(key) = &row.citation_key {
            let key = line(key, &["dim-label", "monospace"]);
            key.set_selectable(true);
            card.append(&key);
        }
        let passage = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        passage.set_visible(false);
        card.append(&passage);
        let preview = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        card.append(&preview);
        let section = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        card.append(&section);
        card.update_property(&[gtk::accessible::Property::Label(&row.title)]);
        let id = row.id.clone();
        self.peek_section.replace(Some((section, passage.clone())));
        self.peek_revision.set(Some(self.revision.get()));
        self.peek.replace(Some(id.clone()));
        self.peek_pane.set_child(Some(&card));
        self.peek_pane.vadjustment().set_value(0.0);
        if !self.peek_pane.get_visible() {
            self.peek_pane.set_visible(true);
            self.search.grab_focus_without_selecting();
        }
        self.fit_frame();
        self.enqueue(Input::Peek(id.clone(), self.revision.get()));
        let expand = Rc::downgrade(self);
        let update = expand.clone();
        preview_window::peek(
            (&preview, passage),
            self.preview_client(),
            preview_client::item_target(&id),
            self.library_file.borrow().clone(),
            revision,
            Rc::new(move |location| {
                if let Some(picker) = expand.upgrade().filter(|picker| picker.revision.get() == revision) {
                    picker.open_preview(&id, location);
                }
            }),
            Rc::new(move |next| {
                if let Some(picker) = update.upgrade() {
                    picker.preview_added(next);
                }
            }),
        );
    }

    /// The engine's citation and reference-list entry for the reference Peek shows,
    /// in the chosen format and with its styling, and where it was cited before.
    pub(super) fn show_peek_text(&self, peek: &PickerPeek) {
        if let Some(demo) = crate::demo_window::current() {
            demo.record(ibis_engine::demo::DemoEvent::Peek);
        }
        let Some((section, passage)) = self.peek_section.borrow().clone() else {
            return;
        };
        while let Some(child) = section.first_child() {
            section.remove(&child);
        }
        let head = |label: &str| {
            section.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            section.append(
                &gtk::Label::builder()
                    .label(label)
                    .xalign(0.0)
                    .css_classes(["caption-heading", "dim-label"])
                    .build(),
            );
        };
        if let Some(sentence) = &peek.sentence {
            while let Some(child) = passage.first_child() {
                passage.remove(&child);
            }
            passage.append(&line(&sentence.place, &["dim-label"]));
            passage.append(&preview_window::sentence(&sentence.words));
            passage.set_visible(true);
        }
        for shown in [peek.citation.as_ref(), peek.entry.as_ref()].into_iter().flatten() {
            head(&shown.label);
            let text = line("", &[]);
            text.set_selectable(true);
            match display_markup(&shown.display, &shown.text) {
                Some(markup) => text.set_markup(&markup),
                None => text.set_text(&shown.text),
            }
            section.append(&text);
        }
        if let Some(note) = &peek.note {
            section.append(&line(note, &["caption", "dim-label"]));
        }
        if let Some(places) = peek.history.as_ref().filter(|places| !places.is_empty()) {
            head(&word("reader-recently-cited"));
            for place in places {
                section.append(&line(place, &[]));
            }
        }
    }
}

fn line(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .xalign(0.0)
        .max_width_chars(36)
        .css_classes(classes.to_vec())
        .build()
}
