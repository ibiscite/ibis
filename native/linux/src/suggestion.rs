//! The picker's one suggestion row, as on the Mac and Windows: when the app
//! in front gives a clue (a recent Zotero highlight, the references selected
//! in Zotero), one row above the results offers it. Typing hides it; the
//! engine decides what it offers and words it.
use crate::layout_tokens::design;
use gtk::prelude::*;
use ibis_core::contract::picker::PickerSuggestion;
use std::cell::Cell;
pub struct SuggestionRow {
    pub row: gtk::Box,
    title: gtk::Label,
    detail: gtk::Label,
    citation: gtk::Label,
    pub cite: gtk::Button,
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
            shown: Cell::new(false),
        }
    }

    pub fn update(&self, suggestion: Option<&PickerSuggestion>) {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::ItemRef;
    use ibis_core::contract::picker::PickerSuggestionKind;

    #[gtk::test]
    fn shows_and_clears_the_offer() {
        let row = SuggestionRow::new();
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
        row.update(Some(&offer));
        assert!(row.row.is_visible());
        assert_eq!(row.title.text(), offer.title);
        assert_eq!(row.detail.text(), offer.excerpt);
        assert_eq!(row.citation.text(), "(Invented 2026a, 2026b)");
        assert_eq!(row.cite.label().as_deref(), Some("Cite Selection"));
        row.update(None);
        assert!(!row.row.is_visible());
    }
}
