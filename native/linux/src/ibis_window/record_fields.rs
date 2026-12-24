//! Native controls for the shared reference form.
use super::*;
use ibis_core::contract::home::{
    HomeLibraryChange, HomeRecordRequest, RecordControl, RecordCreator, RecordDraft, RecordForm, RecordName,
    RecordPerson, RecordValue,
};

fn group(page: &adw::PreferencesPage, title: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    page.add(&group);
    group
}

fn choice(title: &str, labels: &[&str], index: usize) -> adw::ComboRow {
    adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(labels))
        .selected(index as u32)
        .build()
}

fn entry(title: &str, value: &str) -> adw::EntryRow {
    adw::EntryRow::builder().title(title).text(value).build()
}

fn issue(
    group: &adw::PreferencesGroup,
    row: &impl IsA<gtk::Widget>,
    message: &Option<String>,
    focus: &mut Option<gtk::Widget>,
) {
    if let Some(message) = message {
        row.add_css_class("error");
        // Keep the sentence next to its entry. PreferencesGroup places
        // non-row children after the list of rows.
        if row.is::<gtk::ListBoxRow>() {
            group.add(
                &adw::ActionRow::builder()
                    .use_markup(false)
                    .title(message)
                    .css_classes(["error"])
                    .build(),
            );
        } else {
            let sentence = label(message);
            sentence.set_selectable(false);
            sentence.add_css_class("error");
            group.add(&sentence);
        }
        focus.get_or_insert_with(|| row.clone().upcast());
    }
}

struct Person {
    read: Box<dyn Fn() -> RecordPerson>,
}

struct People {
    list: gtk::ListBox,
    rows: RefCell<Vec<Person>>,
    form: Rc<RecordForm>,
}

impl People {
    fn place(&self, row: &gtk::ListBoxRow, destination: Option<i32>) {
        let mut rows = self.rows.borrow_mut();
        let i = row.index();
        if i < 0 || destination.is_some_and(|j| j < 0 || j >= rows.len() as i32) {
            return;
        }
        let person = rows.remove(i as usize);
        self.list.remove(row);
        if let Some(j) = destination {
            self.list.insert(row, j);
            rows.insert(j as usize, person);
            row.grab_focus();
        }
    }

    fn add(self: &Rc<Self>, creator: Option<&RecordCreator>, focus: &mut Option<gtk::Widget>) {
        let w = &self.form.words;
        let person = creator.map(|c| &c.person);
        let origin = person.and_then(|p| p.origin);
        let roles = &self.form.roles;
        let role = choice(
            &w.role,
            &roles.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            roles
                .iter()
                .position(|r| person.is_some_and(|p| p.role == r.role))
                .unwrap_or(0),
        );
        let (family, given, name, org) = match person.map(|p| &p.name) {
            Some(RecordName::Person { family, given }) => (family.as_str(), given.as_str(), "", false),
            Some(RecordName::Organization { name }) => ("", "", name.as_str(), true),
            None => ("", "", "", false),
        };
        let kind = choice(&w.kind, &[&w.person, &w.organization], usize::from(org));
        let family = entry(&w.family, family);
        let given = entry(&w.given, given);
        let name = entry(&w.name, name);
        let group = adw::PreferencesGroup::new();
        group.add(&role);
        group.add(&kind);
        group.add(&family);
        group.add(&given);
        group.add(&name);
        let toggle = glib::clone!(
            #[strong]
            family,
            #[strong]
            given,
            #[strong]
            name,
            move |kind: &adw::ComboRow| {
                family.set_visible(kind.selected() == 0);
                given.set_visible(kind.selected() == 0);
                name.set_visible(kind.selected() == 1);
            }
        );
        toggle(&kind);
        kind.connect_selected_notify(toggle);
        if let Some(c) = creator {
            issue(&group, if org { &name } else { &family }, &c.problem, focus);
        }
        let row = gtk::ListBoxRow::builder()
            .child(&group)
            .activatable(false)
            .focusable(true)
            .build();
        let actions = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .build();
        let handle = gtk::Image::from_icon_name("list-drag-handle-symbolic");
        handle.set_cursor_from_name(Some("grab"));
        actions.append(&handle);
        for (title, delta) in [(&w.up, Some(-1)), (&w.down, Some(1)), (&w.remove, None)] {
            let action = button(title, false);
            action.add_css_class("flat");
            action.connect_clicked(glib::clone!(
                #[weak(rename_to=people)]
                self,
                #[weak]
                row,
                move |_| {
                    people.place(&row, delta.map(|d| row.index() + d));
                }
            ));
            actions.append(&action);
        }
        group.add(&actions);
        let drag = gtk::DragSource::builder().actions(gdk::DragAction::MOVE).build();
        drag.connect_prepare(glib::clone!(
            #[weak]
            row,
            #[upgrade_or]
            None,
            move |_, _, _| Some(gdk::ContentProvider::for_value(&row.to_value()))
        ));
        handle.add_controller(drag);
        let drop = gtk::DropTarget::new(gtk::ListBoxRow::static_type(), gdk::DragAction::MOVE);
        drop.connect_drop(glib::clone!(
            #[weak(rename_to=people)]
            self,
            #[weak]
            row,
            #[upgrade_or]
            false,
            move |_, v, _, _| {
                let Ok(from) = v.get::<gtk::ListBoxRow>() else {
                    return false;
                };
                if from.parent() != row.parent() {
                    return false;
                }
                people.place(&from, Some(row.index()));
                true
            }
        ));
        row.add_controller(drop);
        self.list.append(&row);
        if creator.is_none() {
            family.grab_focus();
        }
        let form = self.form.clone();
        let read = Box::new(move || RecordPerson {
            origin,
            role: form.roles[role.selected() as usize].role,
            name: if kind.selected() == 1 {
                RecordName::Organization {
                    name: name.text().into(),
                }
            } else {
                RecordName::Person {
                    family: family.text().into(),
                    given: given.text().into(),
                }
            },
        });
        self.rows.borrow_mut().push(Person { read });
    }
}

impl Home {
    pub(super) fn edit_library(self: &Rc<Self>, item: Option<ItemRef>) {
        let dialog = adw::Dialog::builder().content_width(560).content_height(700).build();
        self.load_record(dialog, item, None);
    }

    fn load_record(self: &Rc<Self>, dialog: adw::Dialog, item: Option<ItemRef>, draft: Option<RecordDraft>) {
        let opening = draft.is_none();
        let home = self.clone();
        dialog.set_sensitive(false);
        dialog.set_can_close(false);
        glib::spawn_future_local(async move {
            let answer = home
                .call(move |stream| {
                    stream.request_home_record(&HomeRecordRequest {
                        language: ibis_engine::catalogue::language(),
                        item,
                        draft,
                    })
                })
                .await;
            dialog.set_sensitive(true);
            dialog.set_can_close(true);
            match answer {
                Ok(form) => {
                    home.draw_record(&dialog, form);
                    if opening {
                        dialog.present(Some(&home.window));
                    }
                }
                Err(e) if opening => {
                    home.messages.borrow_mut()[slot(HomeSection::Library)] = Some(problem(&e));
                    home.render();
                }
                Err(e) => dialog.set_title(&problem(&e)),
            }
        });
    }

    pub(super) fn draw_record(self: &Rc<Self>, dialog: &adw::Dialog, form: RecordForm) {
        let form = Rc::new(form);
        let w = &form.words;
        dialog.set_title(&w.heading);
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        let cancel = button(&w.cancel, false);
        cancel.connect_clicked(glib::clone!(
            #[weak]
            dialog,
            move |_| {
                dialog.close();
            }
        ));
        let save = button(&w.save, true);
        header.pack_start(&cancel);
        header.pack_end(&save);
        view.add_top_bar(&header);
        let page = adw::PreferencesPage::new();
        let types = group(&page, &w.kind);
        let kind = choice(
            &w.kind,
            &form.types.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(),
            form.types.iter().position(|t| t.id == form.item_type).unwrap_or(0),
        );
        types.add(&kind);
        kind.set_visible(!form.types.is_empty());
        types.set_visible(!form.types.is_empty() || form.problem.is_some());
        let mut focus = None;
        let mut opened: Option<gtk::Widget> = None;
        issue(&types, &kind, &form.problem, &mut focus);
        let group_people = group(&page, &w.people);
        let people = Rc::new(People {
            form: form.clone(),
            list: gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .css_classes(["background"])
                .build(),
            rows: RefCell::new(vec![]),
        });
        group_people.add(&people.list);
        for person in &form.people {
            people.add(Some(person), &mut focus);
        }
        let add = button(&w.add_person, false);
        add.connect_clicked(glib::clone!(
            #[strong]
            people,
            move |_| people.add(None, &mut None)
        ));
        group_people.add(&add);
        group_people.set_visible(!form.roles.is_empty());
        let details = group(&page, &w.details);
        let longer = group(&page, &w.longer);
        longer.set_visible(
            form.fields
                .iter()
                .any(|f| f.visible && f.control == RecordControl::Multiline),
        );
        let mut inputs = Vec::<Box<dyn Fn() -> String>>::new();
        for field in &form.fields {
            match field.control {
                RecordControl::Multiline => {
                    let text = gtk::TextView::builder()
                        .wrap_mode(gtk::WrapMode::WordChar)
                        .input_hints(gtk::InputHints::SPELLCHECK)
                        .build();
                    text.buffer().set_text(&field.value);
                    text.update_property(&[gtk::accessible::Property::Label(&field.label)]);
                    let block = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
                    let title = label(&field.label);
                    title.set_selectable(false);
                    block.append(&title);
                    block.append(&framed(&text, 100));
                    block.set_visible(field.visible);
                    longer.add(&block);
                    issue(&longer, &text, &field.problem, &mut focus);
                    inputs.push(Box::new(move || Self::text(&text)));
                }
                RecordControl::Line | RecordControl::Date | RecordControl::Web => {
                    let input = entry(&field.label, &field.value);
                    if field.control == RecordControl::Web {
                        input.set_input_purpose(gtk::InputPurpose::Url);
                    }
                    input.set_visible(field.visible);
                    details.add(&input);
                    issue(&details, &input, &field.problem, &mut focus);
                    if field.visible && opened.is_none() {
                        opened = Some(input.clone().upcast());
                    }
                    inputs.push(Box::new(move || input.text().into()));
                }
            }
        }
        if let Some(kept) = &form.kept {
            let note = dim(kept);
            note.set_selectable(false);
            details.add(&note);
        }
        let draft = Rc::new(move |index: u32| RecordDraft {
            item_type: form
                .types
                .get(index as usize)
                .map_or_else(|| form.item_type.clone(), |t| t.id.clone()),
            original: form.original.clone(),
            people: people.rows.borrow().iter().map(|p| (p.read)()).collect(),
            values: form
                .fields
                .iter()
                .zip(&inputs)
                .map(|(f, read)| RecordValue {
                    id: f.id.clone(),
                    value: read(),
                })
                .collect(),
        });
        kind.connect_selected_notify(glib::clone!(
            #[weak(rename_to=home)]
            self,
            #[weak]
            dialog,
            #[strong]
            draft,
            move |kind| {
                home.load_record(dialog, None, Some(draft(kind.selected())));
            }
        ));
        save.connect_clicked(glib::clone!(
            #[weak(rename_to=home)]
            self,
            #[weak]
            dialog,
            #[weak]
            kind,
            move |_| {
                if home.busy.get() {
                    return;
                }
                dialog.set_can_close(false);
                dialog.set_sensitive(false);
                home.library.saving.replace(Some(dialog));
                home.change_library(HomeLibraryChange::Save {
                    draft: draft(kind.selected()),
                });
            }
        ));
        view.set_content(Some(&page));
        // Without this the keyboard starts on Cancel, and a typed space closes the form.
        let first = focus.or(if dialog.child().is_none() {
            opened
        } else {
            Some(kind.upcast())
        });
        dialog.set_child(Some(&view));
        AdwDialogExt::set_focus(dialog, first.as_ref());
    }
}
