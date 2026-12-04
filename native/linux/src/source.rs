use adw::prelude::*;
use ibis_core::contract::{CitationAlternative, LibraryChoice, RowSelection, SearchRow};
use std::cell::RefCell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Preview,
    Deliver,
}

pub struct Chooser {
    pub stack: gtk::Stack,
    pub list: gtk::ListBox,
    heading: gtk::Label,
    scrolled: gtk::ScrolledWindow,
    choices: RefCell<Vec<LibraryChoice>>,
    active: RefCell<Option<(LibraryChoice, Purpose)>>,
}

impl Chooser {
    pub fn new(results: &gtk::ScrolledWindow) -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .activate_on_single_click(true)
            .focusable(false)
            .css_classes(["boxed-list"])
            .build();
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(280)
            .build();
        list.set_adjustment(Some(&scrolled.vadjustment()));
        let heading = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["heading"])
            .accessible_role(gtk::AccessibleRole::Heading)
            .build();
        let choices = gtk::Box::new(gtk::Orientation::Vertical, 8);
        choices.append(&heading);
        choices.append(&scrolled);
        let stack = gtk::Stack::builder().vhomogeneous(false).build();
        stack.add_named(results, Some("results"));
        stack.add_named(&choices, Some("sources"));
        Self {
            stack,
            list,
            heading,
            scrolled,
            choices: RefCell::new(Vec::new()),
            active: RefCell::new(None),
        }
    }

    pub fn update(&self, alternative: Option<CitationAlternative>) -> bool {
        let choices = alternative.map_or_else(Vec::new, |alternative| alternative.choices);
        let needs_choice = !choices.is_empty();
        self.choices.replace(choices);
        needs_choice
    }

    pub fn purpose(&self) -> Option<Purpose> {
        self.active.borrow().as_ref().map(|(_, purpose)| *purpose)
    }

    pub fn show(&self, item: Option<usize>, purpose: Purpose, label: &str) -> bool {
        let choices = self.choices.borrow();
        let Some(choice) = item
            .and_then(|item| choices.iter().find(|choice| choice.item == item))
            .or_else(|| choices.first())
        else {
            return false;
        };
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        for output in &choice.candidates {
            let content = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(3)
                .margin_top(8)
                .margin_bottom(8)
                .margin_start(12)
                .margin_end(12)
                .build();
            let name = gtk::Label::builder()
                .label(&output.candidate.source_label)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .xalign(0.0)
                .build();
            content.append(&name);
            if let Some(text) = &output.text {
                let preview = gtk::Label::builder()
                    .label(text)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .xalign(0.0)
                    .css_classes(["dim-label"])
                    .build();
                content.append(&preview);
            }
            let available = output.text.is_some() && output.refusal.is_none();
            let row = gtk::ListBoxRow::builder()
                .child(&content)
                .sensitive(available)
                .selectable(available)
                .activatable(available)
                .focusable(false)
                .build();
            self.list.append(&row);
        }
        self.list.unselect_all();
        self.list.set_sensitive(true);
        self.heading.set_text(label);
        self.list.update_property(&[gtk::accessible::Property::Label(label)]);
        self.stack.set_visible_child_name("sources");
        // Keep both choices in view even when the window was sized for one
        // result. Longer lists and long formatted citations can still scroll.
        let width = self.stack.width();
        let (_, height, _, _) = self
            .list
            .measure(gtk::Orientation::Vertical, if width > 0 { width } else { -1 });
        self.scrolled
            .set_min_content_height(height.min(self.scrolled.max_content_height()));
        self.active.replace(Some((choice.clone(), purpose)));
        true
    }

    pub fn dismiss(&self) -> bool {
        if self.active.borrow_mut().take().is_none() {
            return false;
        }
        self.stack.set_visible_child_name("results");
        true
    }

    pub fn step(&self, step: i32) -> Option<gtk::ListBoxRow> {
        if !self.list.is_sensitive() {
            return None;
        }
        let selected = self.list.selected_row().map(|row| row.index());
        let rows: Vec<_> = (0..)
            .map_while(|index| self.list.row_at_index(index))
            .filter(|row| row.is_selectable())
            .collect();
        let current = selected.and_then(|index| rows.iter().position(|row| row.index() == index));
        let next = match current {
            Some(index) => index.saturating_add_signed(step as isize).min(rows.len() - 1),
            None if step < 0 => rows.len().saturating_sub(1),
            None => 0,
        };
        let row = rows.get(next)?;
        self.list.select_row(Some(row));
        if let Some((bounds, adjustment)) = row.compute_bounds(&self.list).zip(self.list.adjustment()) {
            adjustment.clamp_page(f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
        }
        Some(row.clone())
    }

    pub fn select(&self, row: &gtk::ListBoxRow) -> Option<(usize, RowSelection)> {
        // Use the revision and order the list shows, even if a queued reply
        // updates the alternatives between opening and confirming it.
        let active = self.active.borrow();
        let (choice, _) = active.as_ref()?;
        if !self.list.is_sensitive() || !row.is_selectable() {
            return None;
        }
        let candidate = choice.candidates.get(row.index() as usize)?;
        self.list.set_sensitive(false);
        Some((
            choice.item,
            RowSelection {
                record_id: candidate.candidate.record_id.clone(),
                revision: choice.revision.clone(),
            },
        ))
    }
}

pub fn mark(group: &SearchRow) -> gtk::Button {
    let mut labels = Vec::new();
    for candidate in &group.candidates {
        let source = candidate.source_label.as_str();
        if !labels.contains(&source) {
            labels.push(source);
        }
    }
    let names = labels.join(" · ");
    let label = gtk::Label::builder()
        .label(&names)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(26)
        .css_classes(["caption"])
        .build();
    let mark = gtk::Button::builder()
        .child(&label)
        .tooltip_text(&names)
        .css_classes(["flat"])
        .build();
    mark.update_property(&[gtk::accessible::Property::Label(&names)]);
    mark
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn choose_library_reply_opens_without_selection_and_keeps_exact_output() {
        let revision = "a".repeat(64);
        let candidates = [
            ("marsh.bib", "invented-marsh", "vale2021"),
            ("lanterns.bib", "invented-lanterns", "ValeMarsh21"),
        ]
        .map(|(label, library, key)| {
            json!({
                "candidate": {
                    "record_id": key,
                    "library_id": library,
                    "source_label": label,
                    "key": key,
                    "fingerprint": revision,
                },
                "text": format!("[@{key}]"),
                "confirmed": false,
            })
        });
        let preview: crate::engine::Preview = serde_json::from_value(json!({
            "ticket": "",
            "content_hash": "",
            "text": "",
            "alternative": {
                "outcome": "choose-library",
                "choices": [{
                    "item": 0, "row_id": "invented-row", "reference": "invented-reference",
                    "revision": revision, "candidates": candidates,
                }],
            },
        }))
        .unwrap();
        let chooser = Chooser::new(&gtk::ScrolledWindow::new());
        assert!(chooser.update(preview.alternative));
        let label = crate::word("picker-native-choose-library");
        assert!(chooser.show(None, Purpose::Deliver, &label));
        assert!(chooser.list.selected_row().is_none());
        assert_eq!(chooser.step(1).unwrap().index(), 0);
        assert!(chooser.dismiss());

        assert!(chooser.show(None, Purpose::Deliver, &label));
        assert!(chooser.list.selected_row().is_none());
        let row = chooser.step(-1).unwrap();
        let content = row.child().unwrap();
        let name = content.first_child().and_downcast::<gtk::Label>().unwrap();
        let exact = content.last_child().and_downcast::<gtk::Label>().unwrap();
        assert_eq!(name.text(), "lanterns.bib");
        assert_eq!(exact.text(), "[@ValeMarsh21]");
        assert!(!chooser.update(None));
        let (item, selection) = chooser.select(&row).unwrap();
        assert_eq!(item, 0);
        assert_eq!(selection.record_id, "ValeMarsh21");
        assert_eq!(selection.revision.as_str(), revision);
    }
}
