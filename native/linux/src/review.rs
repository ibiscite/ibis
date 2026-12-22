//! A file's review, shared by the inline finding and the batch dialog.
//! The engine supplies the comparisons and the complete unified diff.
use crate::layout_tokens::design;
use adw::prelude::*;
use gtk::glib;
use ibis_core::contract::change::{ChangePresentation, ChangeSet, EntryChange, EntryChangeKind};
use ibis_core::contract::home::HomeWords;

fn badge(kind: EntryChangeKind, words: &HomeWords) -> gtk::Label {
    let (text, tint) = match kind {
        EntryChangeKind::Added => (&words.change_added, "success"),
        EntryChangeKind::Removed => (&words.change_removed, "error"),
        EntryChangeKind::Changed => (&words.change_changed, "accent"),
        EntryChangeKind::Moved => (&words.change_moved, "dim-label"),
    };
    gtk::Label::builder()
        .label(text)
        .css_classes(["caption-heading", tint])
        .valign(gtk::Align::Center)
        .build()
}

fn entry_row(entry: &EntryChange, words: &HomeWords) -> adw::ExpanderRow {
    let row = adw::ExpanderRow::builder()
        .title(glib::markup_escape_text(&entry.display_key).as_str())
        .subtitle(glib::markup_escape_text(entry.title.as_deref().unwrap_or_default()).as_str())
        .expanded(!entry.fields.is_empty())
        .build();
    row.add_prefix(&badge(entry.change, words));
    for field in &entry.fields {
        let line = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&field.field).as_str())
            .subtitle(glib::markup_escape_text(&field.comparison).as_str())
            .subtitle_selectable(true)
            .css_classes(["property"])
            .build();
        row.add_row(&line);
    }
    row
}

/// Let GTK measure the wrapped rows, keeping the file and actions outside
/// the scrolling area. Only the visible page contributes to the height.
fn review(changes: &ChangeSet, words: &HomeWords, cancel: &gtk::Button, apply: &gtk::Button) -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
    let file = adw::WindowTitle::new(&changes.file, &changes.summary);
    body.append(&file);
    let stack = gtk::Stack::builder().vhomogeneous(false).build();
    let scroll = |child: &gtk::Widget, horizontal| {
        gtk::ScrolledWindow::builder()
            .child(child)
            .hscrollbar_policy(horizontal)
            .propagate_natural_height(true)
            .max_content_height(420)
            .build()
    };
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
    if changes.presentation != ChangePresentation::Diff {
        let entries = adw::PreferencesGroup::new();
        for entry in &changes.entries {
            entries.add(&entry_row(entry, words));
        }
        stack.add_named(&scroll(entries.upcast_ref(), gtk::PolicyType::Never), Some("entries"));
        let show_diff = gtk::ToggleButton::with_label(&words.show_diff);
        show_diff.connect_toggled(glib::clone!(
            #[weak]
            stack,
            move |toggle| stack.set_visible_child_name(if toggle.is_active() { "diff" } else { "entries" })
        ));
        actions.append(&show_diff);
    }
    let diff = gtk::Label::builder()
        .label(&changes.diff)
        .selectable(true)
        .xalign(0.0)
        .css_classes(["monospace"])
        .build();
    diff.update_property(&[gtk::accessible::Property::Label(&words.show_diff)]);
    stack.add_named(&scroll(diff.upcast_ref(), gtk::PolicyType::Automatic), Some("diff"));
    body.append(&stack);
    cancel.set_hexpand(true);
    cancel.set_halign(gtk::Align::End);
    actions.append(cancel);
    actions.append(apply);
    body.append(&actions);
    body
}

pub fn inline(changes: &ChangeSet, words: &HomeWords, decide: impl Fn(bool) + 'static) -> gtk::Box {
    let cancel = gtk::Button::with_label(&words.cancel);
    let apply = gtk::Button::with_label(&changes.apply);
    apply.add_css_class("suggested-action");
    let body = review(changes, words, &cancel, &apply);
    let decide = std::rc::Rc::new(decide);
    cancel.connect_clicked(glib::clone!(
        #[strong]
        decide,
        move |_| decide(false)
    ));
    apply.connect_clicked(move |_| decide(true));
    body
}

pub fn present(parent: &impl IsA<gtk::Widget>, changes: &ChangeSet, words: &HomeWords, apply: impl FnOnce() + 'static) {
    let cancel = gtk::Button::with_label(&words.cancel);
    let apply_button = gtk::Button::with_label(&changes.apply);
    apply_button.add_css_class("suggested-action");
    let body = review(changes, words, &cancel, &apply_button);
    body.set_margin_start(design::GAP_SECTION);
    body.set_margin_end(design::GAP_SECTION);
    body.set_margin_bottom(design::GAP_SECTION);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    let dialog = adw::Dialog::builder()
        .title(&words.review_changes)
        .content_width(560)
        .follows_content_size(true)
        .child(&view)
        .default_widget(&cancel)
        .focus_widget(&cancel)
        .build();
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));
    let pending = std::cell::RefCell::new(Some(apply));
    apply_button.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |button| {
            if let Some(apply) = pending.take() {
                button.set_sensitive(false);
                dialog.close();
                apply();
            }
        }
    ));
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::Fingerprint;
    use ibis_core::contract::change::FieldChange;
    use ibis_core::contract::home::HomeReadRequest;
    use std::cell::Cell;
    use std::rc::Rc;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn batch_fits_short_lists_bounds_long_ones_and_accepts_apply_once() {
        adw::init().unwrap();
        let words = ibis_engine::home::model(HomeReadRequest {
            language: Default::default(),
        })
        .words;
        let changes = |count| ChangeSet {
            file: "refs.bib".into(),
            presentation: ChangePresentation::Batch,
            summary: "Invented changes".into(),
            apply: "Apply".into(),
            destructive: false,
            entries: (0..count)
                .map(|index| {
                    EntryChange::new(
                        EntryChangeKind::Added,
                        format!("lamp{index}"),
                        None,
                        None,
                        vec![FieldChange::new("title".into(), None, Some("{Lamps & Wicks}".into()))],
                    )
                })
                .collect(),
            diff: "+ Lamps & Wicks".into(),
            confirm: Fingerprint::of_bytes(b"review"),
        };
        let height = |count| {
            let body = review(&changes(count), &words, &gtk::Button::new(), &gtk::Button::new());
            body.measure(gtk::Orientation::Vertical, 520).1
        };
        assert!(height(2) < height(12));
        assert_eq!(height(12), height(24));

        let window = adw::Window::new();
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        present(&window, &changes(2), &words, move || count.set(count.get() + 1));
        let dialog = window.visible_dialog().unwrap();
        let cancel = dialog.default_widget().and_downcast::<gtk::Button>().unwrap();
        assert_eq!(cancel.label().as_deref(), Some(words.cancel.as_str()));
        let apply = cancel.next_sibling().and_downcast::<gtk::Button>().unwrap();
        assert!(apply.has_css_class("suggested-action"));
        apply.emit_clicked();
        apply.emit_clicked();
        assert_eq!(calls.get(), 1);
        window.close();
    }
}
