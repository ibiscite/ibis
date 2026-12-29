//! Peek beside the results, and the window that shows a PDF.

use super::*;
use ibis_core::contract::preview::PreviewNext;

impl Picker {
    pub(crate) fn preview_client(self: &Rc<Self>) -> preview_client::Client {
        let id = self.process.borrow().as_ref().map(Process::id);
        let picker = Rc::downgrade(self);
        let owner = move || {
            picker.upgrade().filter(|picker| {
                !picker.closed.get() && id.is_some() && picker.process.borrow().as_ref().map(Process::id) == id
            })
        };
        let current = owner.clone();
        preview_client::Client::new(
            id,
            move || current().is_some(),
            move |method, params| {
                let owner = owner.clone();
                Box::pin(async move {
                    let picker = owner().ok_or(io::ErrorKind::BrokenPipe)?;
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

    pub(super) async fn open_preview(
        self: &Rc<Self>,
        item: &ItemRef,
        attachment: Option<ibis_core::contract::Fingerprint>,
        location: preview_window::Location,
    ) -> bool {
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
        let library_file = self.library_file.borrow().clone();
        preview_window::open(
            &app,
            self.preview_client(),
            preview_client::item_target(item, attachment),
            library_file,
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

    pub(super) fn draw_paper(self: &Rc<Self>, scene: &PickerScene, old: Option<&PickerScene>) {
        let Some(PickerPanel::Paper {
            item,
            paper: peek,
            close,
            buttons,
        }) = &scene.panel
        else {
            return;
        };
        let previous = match old.and_then(|s| s.panel.as_ref()) {
            Some(PickerPanel::Paper { item: prior, paper, .. }) if prior == item => Some(paper.as_ref()),
            _ => None,
        };
        let card = if previous.is_some() {
            panels::contents(&self.paper).unwrap()
        } else {
            let card = panels::panel_box();
            self.paper.set_child(Some(&card));
            card
        };
        // Each part can arrive separately. In particular a late citation
        // should leave the selection in the bibliography and vice versa.
        let mut next = card.first_child();
        let mut part = |same: bool| {
            let section = next.take().and_downcast::<gtk::Box>().unwrap_or_else(|| {
                let section = column();
                card.append(&section);
                section
            });
            next = section.next_sibling();
            if same {
                None
            } else {
                clear(&section);
                Some(section)
            }
        };
        if let Some(section) =
            part(previous.is_some_and(|p| p.heading == peek.heading && p.publication == peek.publication))
        {
            section.append(&heading(&peek.heading));
            for text in &peek.publication {
                section.append(&line(text, &["dim-label"]));
            }
        }
        if let Some(section) = part(previous.is_some_and(|p| p.sentence == peek.sentence)) {
            section.set_visible(peek.sentence.is_some());
            if let Some(sentence) = &peek.sentence {
                section.append(&line(&sentence.place, &["dim-label"]));
                section.append(&preview_window::sentence(&sentence.words));
            }
        }
        if let Some(section) = part(previous.is_some_and(|p| p.pending == peek.pending)) {
            section.set_visible(peek.pending);
            if peek.pending {
                section.append(&gtk::Spinner::builder().spinning(true).build());
            }
        }
        for (shown, prior) in [
            (peek.citation.as_ref(), previous.and_then(|p| p.citation.as_ref())),
            (peek.entry.as_ref(), previous.and_then(|p| p.entry.as_ref())),
        ] {
            let same = previous.is_some()
                && match (shown, prior) {
                    (Some(a), Some(b)) => a.label == b.label && a.text == b.text && a.display == b.display,
                    (None, None) => true,
                    _ => false,
                };
            if let Some(section) = part(same) {
                section.set_visible(shown.is_some());
                if let Some(shown) = shown {
                    head(&section, &shown.label);
                    let text = line(&shown.text, &[]);
                    text.set_selectable(true);
                    if let Some(markup) = display_markup(&shown.display, &shown.text) {
                        text.set_markup(&markup);
                    }
                    section.append(&text);
                }
            }
        }
        if let Some(section) = part(previous.is_some_and(|p| p.note == peek.note)) {
            section.set_visible(peek.note.is_some());
            if let Some(note) = &peek.note {
                section.append(&line(note, &["caption", "dim-label"]));
            }
        }
        if let Some(section) = part(previous.is_some_and(|p| p.history == peek.history)) {
            let history = peek.history.as_ref().filter(|places| !places.is_empty());
            section.set_visible(history.is_some());
            if let Some(places) = history {
                head(&section, &word("reader-recently-cited"));
                for place in places {
                    section.append(&line(place, &[]));
                }
            }
        }
        if let Some(section) = part(
            previous.is_some()
                && old.is_some_and(|s| {
                    matches!(&s.panel, Some(PickerPanel::Paper {buttons: prior, ..}) if prior == buttons)
                        && reply::same_buttons(s, scene, buttons.iter())
                }),
        ) {
            section.set_visible(!buttons.is_empty());
            self.actions(scene, &section, buttons);
        }
        self.close_button(&card, scene, close, old);
    }
}

fn head(section: &gtk::Box, text: &str) {
    section.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    section.append(
        &gtk::Label::builder()
            .label(text)
            .xalign(0.)
            .css_classes(["caption-heading", "dim-label"])
            .build(),
    );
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
