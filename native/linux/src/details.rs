use crate::word;
use gtk::{glib, prelude::*};
use ibis_core::contract::picker::{PickerEntry, PickerForm, PickerIntent, PickerLocator};
use ibis_core::contract::{CitationForm, Locator};
use std::rc::Rc;

pub fn menu(
    entries: &[PickerEntry],
    keep_order: Option<bool>,
    edit: impl Fn(usize) + 'static,
    send: impl Fn(PickerIntent) + 'static,
) -> gtk::Box {
    let edit = Rc::new(edit);
    let send = Rc::new(send);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for (index, entry) in entries.iter().enumerate() {
        let title = match &entry.note {
            Some(note) => format!("{} · {note}", entry.row.title),
            None => entry.row.title.clone(),
        };
        let row = gtk::Expander::builder()
            .label(&title)
            .expanded(entries.len() == 1)
            .build();
        let actions = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let edit = Rc::clone(&edit);
        add_button(&actions, "picker-native-edit-page", move || edit(index));
        if entry.added {
            for (label, step) in [("picker-native-move-earlier", -1), ("picker-native-move-later", 1)] {
                let neighbor = index.checked_add_signed(step as isize).and_then(|i| entries.get(i));
                if neighbor.is_some_and(|entry| entry.added) {
                    let item = entry.row.id.clone();
                    let send = Rc::clone(&send);
                    add_button(&actions, label, move || {
                        send(PickerIntent::Reorder {
                            item: item.clone(),
                            step,
                        })
                    });
                }
            }
            let item = entry.row.id.clone();
            let send = Rc::clone(&send);
            add_button(&actions, "key-remove-from-citation", move || {
                send(PickerIntent::Remove { item: item.clone() })
            });
        }
        row.set_child(Some(&actions));
        list.append(&row);
    }
    if let Some(on) = keep_order {
        let check = gtk::CheckButton::with_label(&word("picker-keep-my-order"));
        check.set_active(on);
        check.connect_toggled(move |check| send(PickerIntent::KeepOrder { on: check.is_active() }));
        list.append(&check);
    }
    list
}

fn add_button(parent: &gtk::Box, label: &str, perform: impl Fn() + 'static) {
    let button = gtk::Button::with_label(&word(label));
    button.connect_clicked(move |_| perform());
    parent.append(&button);
}

pub fn editor(
    entry: &PickerEntry,
    locators: &[PickerLocator],
    forms: &[&PickerForm],
    send: impl Fn(PickerIntent) + 'static,
    close: impl Fn() + 'static,
) -> (gtk::Box, gtk::Entry) {
    let fields = gtk::Box::new(gtk::Orientation::Vertical, 6);
    fields.append(&gtk::Label::builder().label(&entry.row.title).wrap(true).build());
    let locator_names: Vec<_> = locators.iter().map(|option| option.name.as_str()).collect();
    let kind = gtk::DropDown::from_strings(&locator_names);
    let term = entry
        .details
        .locator
        .as_ref()
        .map_or(ibis_core::contract::LocatorTerm::Page, |locator| locator.term);
    kind.set_selected(locators.iter().position(|option| option.term == term).unwrap_or(0) as u32);
    field(&fields, "citation-details-locator-type", &kind);
    let locator = gtk::Entry::new();
    if let Some(value) = &entry.details.locator {
        locator.set_text(&value.value);
    }
    let name = locator_names.get(kind.selected() as usize).copied().unwrap_or("");
    locator.update_property(&[gtk::accessible::Property::Label(name)]);
    fields.append(&locator);
    let before = gtk::Entry::builder()
        .text(entry.details.prefix.as_deref().unwrap_or_default())
        .placeholder_text(word("picker-native-before-example"))
        .build();
    field(&fields, "citation-details-prefix", &before);
    let after = gtk::Entry::builder()
        .text(entry.details.suffix.as_deref().unwrap_or_default())
        .placeholder_text(word("picker-native-after-example"))
        .build();
    field(&fields, "citation-details-suffix", &after);
    let names: Vec<_> = forms.iter().map(|option| option.name.as_str()).collect();
    let form = gtk::DropDown::from_strings(&names);
    let current = entry.details.form.unwrap_or_default();
    form.set_selected(forms.iter().position(|option| option.form == current).unwrap_or(0) as u32);
    if names.len() > 1 {
        field(&fields, "citation-details-form", &form);
    }
    let terms: Vec<_> = locators
        .iter()
        .map(|option| (option.term, option.name.clone()))
        .collect();
    let forms: Vec<_> = forms.iter().map(|option| option.form).collect();
    let item = entry.row.id.clone();
    let saved = entry.details.clone();
    let changed = Rc::new(gtk::glib::clone!(
        #[weak]
        locator,
        #[weak]
        before,
        #[weak]
        after,
        #[weak]
        kind,
        #[weak]
        form,
        move || {
            let mut details = saved.clone();
            if let Some((term, name)) = terms.get(kind.selected() as usize) {
                locator.update_property(&[gtk::accessible::Property::Label(name)]);
                details.locator = (!locator.text().trim().is_empty()).then(|| Locator {
                    term: *term,
                    value: locator.text().to_string(),
                });
            }
            details.prefix = (!before.text().is_empty()).then(|| before.text().to_string());
            details.suffix = (!after.text().is_empty()).then(|| after.text().to_string());
            if let Some(form) = forms.get(form.selected() as usize) {
                details.form = (*form != CitationForm::Normal).then_some(*form);
            }
            send(PickerIntent::Details {
                item: item.clone(),
                details,
            });
        }
    ));
    for entry in [&locator, &before, &after] {
        let changed = Rc::clone(&changed);
        entry.connect_changed(move |_| changed());
    }
    let closed = Rc::new(close);
    for entry in [&locator, &before, &after] {
        let closed = Rc::clone(&closed);
        entry.connect_activate(move |_| closed());
    }
    let on_kind = Rc::clone(&changed);
    kind.connect_selected_notify(move |_| on_kind());
    form.connect_selected_notify(move |_| changed());
    (fields, locator)
}

fn field(parent: &gtk::Box, id: &str, widget: &impl IsA<gtk::Widget>) {
    let label = gtk::Label::builder()
        .label(word(id))
        .xalign(0.0)
        .mnemonic_widget(widget)
        .build();
    widget
        .upcast_ref::<gtk::Widget>()
        .update_relation(&[gtk::accessible::Relation::LabelledBy(&[label.upcast_ref()])]);
    parent.append(&label);
    parent.append(widget);
}
