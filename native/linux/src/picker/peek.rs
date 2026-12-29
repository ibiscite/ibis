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
                        .filter(|picker| {
                            !picker.closed.get() && picker.process.borrow().as_ref().map(Process::id) == id
                        })
                        .ok_or(io::ErrorKind::BrokenPipe)?;
                    let (answer, reply) = tokio::sync::oneshot::channel();
                    picker.send(Message::Preview(method, params, answer));
                    drop(picker);
                    reply.await.map_err(|_| io::ErrorKind::BrokenPipe)?
                })
            },
        )
    }

    /// The reader shares the session. Its edits arrive as scene news.
    pub(super) fn preview_added(self: &Rc<Self>, _next: PreviewNext) {
        if let Some(window) = self.search.root().and_downcast::<gtk::Window>()
            && window.is_visible()
        {
            window.present();
            self.search.grab_focus_without_selecting();
        }
    }

    pub(super) async fn open_preview(self: &Rc<Self>, item: &ItemRef, location: preview_window::Location) -> bool {
        let Some(app) = self
            .search
            .root()
            .and_downcast::<gtk::Window>()
            .and_then(|window| window.application())
            .and_downcast::<adw::Application>()
        else {
            return false;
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
        )
        .await
        .is_ok()
    }

    pub(super) fn paper(&self, section: &gtk::Box, peek: &PickerPeek) {
        section.append(&heading(&peek.heading));
        for text in &peek.publication {
            section.append(&line(text, &["dim-label"]));
        }
        let passage = column();
        section.append(&passage);
        if peek.pending {
            section.append(&gtk::Spinner::builder().spinning(true).build());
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
