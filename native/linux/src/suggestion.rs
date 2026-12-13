//! The picker's one suggestion row, as on the Mac and Windows: when the app
//! in front gives a clue (a recent Zotero highlight, the references selected
//! in Zotero), one row above the results offers it. Typing hides it; the
//! engine decides what it offers and words it.
use crate::layout_tokens::design;
use gtk::glib;
use gtk::prelude::*;
use ibis_core::contract::picker::PickerSuggestion;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// How often an opening asks again while the engine is still reading.
const POLL: Duration = Duration::from_millis(100);

pub struct SuggestionRow {
    pub row: gtk::Box,
    title: gtk::Label,
    detail: gtk::Label,
    citation: gtk::Label,
    pub cite: gtk::Button,
    /// Rises with every update, so only the latest waiting check asks again.
    generation: Rc<Cell<u64>>,
    shown: Cell<bool>,
}

impl SuggestionRow {
    pub fn new() -> Self {
        let title = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["heading"])
            .build();
        let detail = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .lines(2)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["caption", "dim-label"])
            .build();
        let citation = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["caption"])
            .build();
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_TIGHT)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        text.append(&title);
        text.append(&detail);
        text.append(&citation);
        let cite = gtk::Button::builder()
            .valign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        let row = gtk::Box::builder()
            .spacing(design::GAP_GROUP)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .visible(false)
            .css_classes(["ibis-suggestion"])
            .build();
        row.append(&text);
        row.append(&cite);
        Self {
            row,
            title,
            detail,
            citation,
            cite,
            generation: Rc::default(),
            shown: Cell::new(false),
        }
    }

    /// Show the engine's suggestion, or none. While the engine is still
    /// reading, `ask_again` runs once after a short wait.
    pub fn update(&self, suggestion: Option<&PickerSuggestion>, pending: bool, ask_again: impl FnOnce() + 'static) {
        match suggestion {
            Some(shown) => {
                self.title.set_text(&shown.title);
                let detail = match &shown.page {
                    Some(page) => format!("{page} · {}", shown.excerpt),
                    None => shown.excerpt.clone(),
                };
                self.detail.set_text(&detail);
                self.detail.set_visible(!detail.is_empty());
                self.citation.set_text(shown.citation.as_deref().unwrap_or_default());
                self.citation.set_visible(shown.citation.is_some());
                self.cite.set_label(&shown.action_label);
                self.row.update_property(&[gtk::accessible::Property::Label(&format!(
                    "{}, {}",
                    shown.action_label, shown.title
                ))]);
                if !self.shown.replace(true) {
                    // Screen readers hear the offer once, as the Mac announces it.
                    self.row.announce(
                        &format!("{}: {}", shown.action_label, shown.title),
                        gtk::AccessibleAnnouncementPriority::Medium,
                    );
                }
            }
            None => self.shown.set(false),
        }
        self.row.set_visible(suggestion.is_some());
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        if pending && suggestion.is_none() {
            let latest = Rc::clone(&self.generation);
            glib::timeout_add_local_once(POLL, move || {
                if latest.get() == generation {
                    ask_again();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::ItemRef;
    use ibis_core::contract::picker::PickerSuggestionKind;

    #[gtk::test]
    fn shows_the_offer_and_asks_again_only_while_reading() {
        let row = SuggestionRow::new();
        let asked = Rc::new(Cell::new(0));
        let ask = || {
            let asked = Rc::clone(&asked);
            move || asked.set(asked.get() + 1)
        };
        row.update(None, true, ask());
        assert!(!row.row.is_visible());
        // A newer reply replaces the waiting check, so only one ask follows.
        row.update(None, true, ask());
        let context = glib::MainContext::default();
        let started = std::time::Instant::now();
        while started.elapsed() < POLL * 3 {
            context.iteration(false);
        }
        assert_eq!(asked.get(), 1);

        let offer = PickerSuggestion {
            kind: PickerSuggestionKind::ZoteroSelection,
            item: ItemRef {
                library: ibis_core::contract::LibraryId::new("invented").unwrap(),
                key: "SYNTH234".into(),
            },
            title: "2 references selected in Zotero".into(),
            page: None,
            excerpt: "Invented atlas · Invented harbour charts".into(),
            citation: Some("(Invented 2026a, 2026b)".into()),
            action_label: "Cite Selection".into(),
        };
        row.update(Some(&offer), false, ask());
        assert!(row.row.is_visible());
        assert_eq!(row.title.text(), offer.title);
        assert_eq!(row.detail.text(), offer.excerpt);
        assert_eq!(row.citation.text(), "(Invented 2026a, 2026b)");
        assert_eq!(row.cite.label().as_deref(), Some("Cite Selection"));
        row.update(None, false, ask());
        assert!(!row.row.is_visible());
    }
}
