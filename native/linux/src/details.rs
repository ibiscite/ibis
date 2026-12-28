use crate::layout_tokens::design;
use crate::word;
use adw::prelude::*;
use gtk::glib;
use ibis_core::contract::picker::{
    PickerDetailControl, PickerEditTarget, PickerEntry, PickerForm, PickerIntent, PickerLocator,
};
use ibis_core::contract::{CitationForm, Locator};
use std::rc::Rc;

/// Reserve the buttons' width so the byline stays in place when the actions are revealed.
fn reveal_row_actions(row: &gtk::ListBoxRow, actions: &gtk::Box) -> gtk::Stack {
    let stack = gtk::Stack::new();
    stack.add_named(&gtk::Box::new(gtk::Orientation::Horizontal, 0), Some("space"));
    stack.add_named(actions, Some("actions"));
    let hover = gtk::EventControllerMotion::new();
    let update = glib::clone!(
        #[weak]
        row,
        #[weak]
        stack,
        #[weak]
        hover,
        move || {
            stack.set_visible_child_name(if row.is_selected() || hover.contains_pointer() {
                "actions"
            } else {
                "space"
            });
        }
    );
    let hover_update = update.clone();
    hover.connect_contains_pointer_notify(move |_| hover_update());
    row.connect_state_flags_changed(move |_, _| update());
    row.add_controller(hover);
    stack
}

/// The opened shelf's references. The row edits its locator, with occurrence-specific
/// removal on the row and the other edit actions in its context menu.
pub fn references(
    entries: &[PickerEntry],
    repeat_reference: Option<&str>,
    show_type: bool,
    edit: impl Fn(PickerEditTarget) + 'static,
    send: impl Fn(PickerIntent) + 'static,
) -> gtk::ListBox {
    let edit = Rc::new(edit);
    let send = Rc::new(send);
    let list = gtk::ListBox::builder()
        .activate_on_single_click(true)
        .selection_mode(gtk::SelectionMode::Browse)
        .css_classes(["navigation-sidebar", "ibis-results"])
        .build();
    let targets: Vec<_> = entries.iter().map(|entry| entry.edit_target.clone()).collect();
    let activate = Rc::clone(&edit);
    list.connect_row_activated(move |_, row| {
        if let Some(target) = targets.get(row.index() as usize) {
            activate(target.clone());
        }
    });
    for (index, entry) in entries.iter().enumerate() {
        let icon = if entry.added {
            Some("object-select-symbolic")
        } else {
            show_type.then(|| crate::icons::type_icon(entry.row.kind, entry.row.item_type.as_deref()))
        };
        let (row, trailing) = crate::picker::rows::reference_row(&entry.row, entry.note.as_deref(), icon, entry.added);
        list.append(&row);

        let item = entry.row.id.clone();
        let occurrence = entry.edit_target.occurrence;
        let remove = occurrence.map(|occurrence| {
            let item = item.clone();
            let send = Rc::clone(&send);
            Rc::new(move || {
                send(PickerIntent::Remove {
                    item: item.clone(),
                    occurrence: Some(occurrence),
                })
            })
        });
        if let Some(remove) = &remove {
            let button = crate::picker::rows::row_action("list-remove-symbolic", &word("key-remove-from-citation"));
            let remove = Rc::clone(remove);
            button.connect_clicked(move |_| remove());
            let actions = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            actions.append(&button);
            trailing.append(&reveal_row_actions(&row, &actions));
        }

        let earlier = index > 0 && entries[index - 1].added;
        let later = entries.get(index + 1).is_some_and(|entry| entry.added);
        let move_item = {
            let send = Rc::clone(&send);
            let item = item.clone();
            move |step| {
                if occurrence.is_some() && (if step < 0 { earlier } else { later }) {
                    send(PickerIntent::Reorder {
                        item: item.clone(),
                        occurrence,
                        step,
                    });
                }
            }
        };

        let repeat_reference = repeat_reference.map(str::to_owned);
        let menu = {
            let target = entry.edit_target.clone();
            let edit = Rc::clone(&edit);
            let send = Rc::clone(&send);
            let move_item = move_item.clone();
            let remove = remove.clone();
            move |row: &gtk::ListBoxRow| {
                let popover = gtk::Popover::new();
                popover.set_parent(row);
                let buttons = gtk::Box::new(gtk::Orientation::Vertical, 0);
                let edit = Rc::clone(&edit);
                let target = target.clone();
                menu_button(&buttons, &popover, &word("picker-native-edit-page"), move || {
                    edit(target.clone())
                });
                if let Some(occurrence) = occurrence {
                    if let Some(label) = &repeat_reference {
                        let send = Rc::clone(&send);
                        menu_button(&buttons, &popover, label, move || {
                            send(PickerIntent::Repeat { occurrence })
                        });
                    }
                    for (enabled, label, step) in [
                        (earlier, "picker-native-move-earlier", -1),
                        (later, "picker-native-move-later", 1),
                    ] {
                        if enabled {
                            let move_item = move_item.clone();
                            menu_button(&buttons, &popover, &word(label), move || move_item(step));
                        }
                    }
                    if let Some(remove) = &remove {
                        let remove = Rc::clone(remove);
                        menu_button(&buttons, &popover, &word("key-remove-from-citation"), move || remove());
                    }
                }
                popover.set_child(Some(&buttons));
                popover.connect_closed(|popover| popover.unparent());
                popover.popup();
            }
        };

        let mouse = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_SECONDARY).build();
        mouse.connect_pressed(glib::clone!(
            #[weak]
            row,
            #[strong]
            menu,
            move |_, _, _, _| menu(&row)
        ));
        row.add_controller(mouse);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            row,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                use gtk::gdk::{Key, ModifierType};
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                match (key, modifiers) {
                    (Key::Menu, m) if m.is_empty() => menu(&row),
                    (Key::F10, ModifierType::SHIFT_MASK) => menu(&row),
                    (Key::BackSpace | Key::Delete, m) if m.is_empty() => {
                        let Some(remove) = &remove else {
                            return glib::Propagation::Proceed;
                        };
                        remove();
                    }
                    (Key::Up, ModifierType::ALT_MASK) => move_item(-1),
                    (Key::Down, ModifierType::ALT_MASK) => move_item(1),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        row.add_controller(keys);
    }
    list
}

fn menu_button(parent: &gtk::Box, popover: &gtk::Popover, label: &str, perform: impl Fn() + 'static) {
    let button = gtk::Button::builder()
        .label(label)
        .css_classes(["flat", "ibis-menu-item"])
        .build();
    button.connect_clicked(glib::clone!(
        #[weak]
        popover,
        move |_| {
            popover.popdown();
            perform();
        }
    ));
    parent.append(&button);
}

pub fn editor(
    entry: &PickerEntry,
    locators: &[PickerLocator],
    forms: &[&PickerForm],
    tab_order: &[PickerDetailControl],
    close: impl Fn() + 'static,
    send: impl Fn(PickerIntent) + 'static,
    cite: impl Fn() + 'static,
) -> (gtk::Box, adw::EntryRow) {
    // libadwaita rows in one boxed list, as GNOME draws a short form in a popover.
    let fields = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .build();
    fields.append(
        &gtk::Label::builder()
            .label(&entry.row.title)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .css_classes(["heading"])
            .build(),
    );
    let rows = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    let locator_names: Vec<_> = locators.iter().map(|option| option.name.as_str()).collect();
    let kind = adw::ComboRow::builder()
        .title(word("citation-details-locator-type"))
        .model(&gtk::StringList::new(&locator_names))
        .build();
    let kinds = locators.iter().position(|option| option.term == entry.locator_kind);
    kind.set_selected(kinds.unwrap_or(0) as u32);
    rows.append(&kind);
    let name = locator_names.get(kind.selected() as usize).copied().unwrap_or("");
    let locator = adw::EntryRow::builder().title(name).build();
    if let Some(value) = &entry.details.locator {
        locator.set_text(&value.value);
    }
    rows.append(&locator);
    let before = adw::EntryRow::builder()
        .title(word("citation-details-prefix"))
        .text(entry.details.prefix.as_deref().unwrap_or_default())
        .tooltip_text(word("picker-native-before-example"))
        .build();
    rows.append(&before);
    let after = adw::EntryRow::builder()
        .title(word("citation-details-suffix"))
        .text(entry.details.suffix.as_deref().unwrap_or_default())
        .tooltip_text(word("picker-native-after-example"))
        .build();
    rows.append(&after);
    let names: Vec<_> = forms.iter().map(|option| option.name.as_str()).collect();
    let form = adw::ComboRow::builder()
        .title(word("citation-details-form"))
        .model(&gtk::StringList::new(&names))
        .build();
    let current = entry.details.form.unwrap_or_default();
    form.set_selected(forms.iter().position(|option| option.form == current).unwrap_or(0) as u32);
    // Always in the list: the other fields read it, so without it their changes would be lost.
    form.set_visible(names.len() > 1);
    rows.append(&form);
    fields.append(&rows);
    let controls: Vec<&gtk::Widget> = tab_order
        .iter()
        .map(|control| match control {
            PickerDetailControl::LocatorKind => kind.upcast_ref(),
            PickerDetailControl::LocatorValue => locator.upcast_ref(),
            PickerDetailControl::Prefix => before.upcast_ref(),
            PickerDetailControl::Suffix => after.upcast_ref(),
            PickerDetailControl::ShowAs => form.upcast_ref(),
        })
        .filter(|row: &&gtk::Widget| row.is_visible())
        .collect();
    let close = Rc::new(close);
    for (index, row) in controls.iter().enumerate() {
        let previous = index.checked_sub(1).map(|i| controls[i].downgrade());
        let next = controls.get(index + 1).map(|widget| widget.downgrade());
        let close = close.clone();
        // Bubble after the field and its input method have had the key.
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            let target = match key {
                gtk::gdk::Key::Tab if modifiers.is_empty() => &next,
                gtk::gdk::Key::Tab | gtk::gdk::Key::ISO_Left_Tab if modifiers == gtk::gdk::ModifierType::SHIFT_MASK => {
                    &previous
                }
                _ => return glib::Propagation::Proceed,
            };
            if let Some(widget) = target.as_ref().and_then(|target| target.upgrade()) {
                widget.grab_focus();
            } else {
                close();
            }
            glib::Propagation::Stop
        });
        row.add_controller(keys);
    }
    let terms: Vec<_> = locators
        .iter()
        .map(|option| (option.term, option.name.clone()))
        .collect();
    let forms: Vec<_> = forms.iter().map(|option| option.form).collect();
    let target = entry.edit_target.clone();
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
                locator.set_title(name);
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
                target: target.clone(),
                details,
                keep_search: None,
            });
        }
    ));
    for entry in [&locator, &before, &after] {
        let changed = Rc::clone(&changed);
        entry.connect_changed(move |_| changed());
    }
    let cite = Rc::new(cite);
    for entry in [&locator, &before, &after] {
        let cite = Rc::clone(&cite);
        entry.connect_entry_activated(move |_| cite());
    }
    let on_kind = Rc::clone(&changed);
    kind.connect_selected_notify(move |_| on_kind());
    form.connect_selected_notify(move |_| changed());
    (fields, locator)
}
