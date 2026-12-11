//! Review Changes: a change to a library file, entry by entry or as its diff,
//! before it is made. The engine's `ChangeSet` gives every word but the
//! labels; Apply sends back its `confirm`, as on the Mac.
use adw::prelude::*;
use gtk::glib;
use ibis_core::contract::change::{ChangeSet, EntryChange, EntryChangeKind};
use ibis_core::contract::home::HomeWords;

fn badge(kind: EntryChangeKind, words: &HomeWords) -> gtk::Label {
    let (text, tint) = match kind {
        EntryChangeKind::Added => (&words.change_added, "success"),
        EntryChangeKind::Removed => (&words.change_removed, "error"),
        EntryChangeKind::Changed => (&words.change_changed, "accent"),
        EntryChangeKind::Moved => (&words.change_moved, "dim-label"),
    };
    // The word says it too, so colour is never the only signal.
    gtk::Label::builder()
        .label(text)
        .css_classes(["caption-heading", tint])
        .valign(gtk::Align::Center)
        .build()
}

fn entry_row(entry: &EntryChange, words: &HomeWords) -> adw::ExpanderRow {
    let key = match &entry.new_key {
        Some(next) => format!("{} → {next}", entry.key),
        None => entry.key.clone(),
    };
    let row = adw::ExpanderRow::builder()
        .title(glib::markup_escape_text(&key).as_str())
        .subtitle(glib::markup_escape_text(entry.title.as_deref().unwrap_or_default()).as_str())
        .expanded(entry.change != EntryChangeKind::Removed && !entry.fields.is_empty())
        .build();
    row.add_prefix(&badge(entry.change, words));
    if entry.change == EntryChangeKind::Removed {
        return row;
    }
    for field in &entry.fields {
        let before = field.before.as_deref().map(glib::markup_escape_text);
        let after = glib::markup_escape_text(field.after.as_deref().unwrap_or_default());
        let change = match before.filter(|_| entry.change != EntryChangeKind::Added) {
            Some(before) => format!("<s>{before}</s> → {after}"),
            None => after.to_string(),
        };
        let line = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&field.field).as_str())
            .subtitle(&change)
            .subtitle_selectable(true)
            .css_classes(["property"])
            .build();
        row.add_row(&line);
    }
    row
}

/// Show `changes` over `parent`. Apply calls `apply` with the dialog, which
/// stays open, insensitive, until the caller closes it.
pub fn present(
    parent: &impl IsA<gtk::Widget>,
    changes: &ChangeSet,
    words: &HomeWords,
    apply: impl Fn(&adw::Dialog) + 'static,
) {
    let entries = adw::PreferencesGroup::new();
    for entry in &changes.entries {
        entries.add(&entry_row(entry, words));
    }
    let list = adw::PreferencesPage::new();
    list.add(&entries);

    let diff = gtk::TextView::builder()
        .editable(false)
        .monospace(true)
        .wrap_mode(gtk::WrapMode::None)
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(12)
        .right_margin(12)
        .build();
    diff.buffer().set_text(&changes.diff);
    diff.update_property(&[gtk::accessible::Property::Label(&words.show_diff)]);
    let diff = gtk::ScrolledWindow::builder().child(&diff).vexpand(true).build();

    let stack = gtk::Stack::new();
    stack.add_named(&list, Some("entries"));
    stack.add_named(&diff, Some("diff"));

    let cancel = gtk::Button::with_label(&words.cancel);
    let apply_button = gtk::Button::builder()
        .label(&changes.apply)
        .css_classes(["suggested-action"])
        .sensitive(!changes.diff.is_empty())
        .build();
    let header = adw::HeaderBar::builder()
        .title_widget(&adw::WindowTitle::new(&words.review_changes, &changes.summary))
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    header.pack_start(&cancel);
    header.pack_end(&apply_button);

    let show_diff = gtk::ToggleButton::builder()
        .label(&words.show_diff)
        .halign(gtk::Align::Center)
        .build();
    show_diff.connect_toggled(glib::clone!(
        #[weak]
        stack,
        move |toggle| stack.set_visible_child_name(if toggle.is_active() { "diff" } else { "entries" })
    ));
    let bottom = gtk::ActionBar::new();
    bottom.set_center_widget(Some(&show_diff));

    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&stack));
    view.add_bottom_bar(&bottom);

    let dialog = adw::Dialog::builder()
        .title(&words.review_changes)
        .content_width(560)
        .content_height(560)
        .child(&view)
        .default_widget(&apply_button)
        .build();
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));
    apply_button.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[weak]
        view,
        move |_| {
            view.set_sensitive(false);
            apply(&dialog);
        }
    ));
    dialog.present(Some(parent));
}
