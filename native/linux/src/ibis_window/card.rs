//! The engine's card, drawn once for every kind. The dialog, its rows and its
//! place stay while the engine answers.
use super::*;
use ibis_core::contract::home::{
    CardAct, CardAsk, CardButton, CardRole, CardRow, CardTick, CardTyped, HomeCard, HomeLibraryChange,
};

pub(super) struct Sheet {
    dialog: adw::Dialog,
    error: gtk::Label,
    message: gtk::Label,
    heading: gtk::Label,
    apply: gtk::Button,
    cancel: gtk::Button,
    actions: gtk::Box,
    list: gtk::ListView,
    rows: gio::ListStore,
    scroll: gtk::ScrolledWindow,
    base: Cell<u64>,
    revision: Cell<u64>,
    lost: RefCell<Vec<(CardRole, String)>>,
    /// The row that takes the keyboard once it is drawn.
    focus: RefCell<Option<String>>,
    /// A button was pressed, so the answer starts at its top.
    pressed: Cell<bool>,
    /// What was typed since the last answer.
    typed: RefCell<std::collections::BTreeMap<String, String>>,
}

fn check(row: &CardRow, tick: CardTick, answer: impl Fn(CardAct) + 'static) -> gtk::CheckButton {
    let check = gtk::CheckButton::new();
    let mut text = row.title.clone().unwrap_or_default();
    if let Some(line) = &row.line {
        text.push_str(&format!(
            "\n− {}\n+ {}\n{}",
            line.before,
            line.after,
            row.details.join("\n")
        ));
    }
    let title = label(&text);
    title.set_selectable(false);
    check.set_child(Some(&title));
    check.update_property(&[gtk::accessible::Property::Label(&text)]);
    check.set_active(tick.on);
    check.set_sensitive(tick.enabled);
    let id = row.id.clone();
    check.connect_toggled(move |check| {
        if check.is_active() != tick.on {
            check.set_active(tick.on);
            answer(CardAct::Set {
                row: id.clone(),
                on: !tick.on,
            });
        }
    });
    check
}

impl Home {
    pub(super) fn lost_card(&self, work: &HomeWork) -> Option<String> {
        let HomeWork::Card {
            revision,
            act: CardAct::Press { button, .. },
            ..
        } = work
        else {
            return None;
        };
        let sheet = self.library.card.borrow().clone()?;
        if sheet.revision.get() != *revision {
            return None;
        }
        let lost = sheet.lost.borrow().iter().find(|(role, _)| role == button)?.1.clone();
        self.library.saving.take();
        self.dismiss_card();
        self.library.stale.set(true);
        self.overview_stale.set(true);
        Some(lost)
    }

    pub(super) fn inline_card(self: &Rc<Self>, card: &HomeCard) -> gtk::Box {
        let part = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        let heading = label(&card.heading);
        heading.add_css_class("heading");
        part.append(&heading);
        let revision = card.base;
        if let Some(message) = &card.message {
            part.append(&dim(message));
        }
        for row in &card.rows {
            if let Some(choice) = &row.choice {
                let options: Vec<_> = choice.options.iter().map(String::as_str).collect();
                let menu = gtk::DropDown::from_strings(&options);
                menu.set_selected(choice.selected as u32);
                menu.update_property(&[gtk::accessible::Property::Label(&card.heading)]);
                let weak = Rc::downgrade(self);
                let id = row.id.clone();
                menu.connect_selected_notify(move |menu| {
                    if let Some(home) = weak.upgrade()
                        && !home.busy.get()
                    {
                        let act = CardAct::Choose {
                            row: id.clone(),
                            option: menu.selected() as usize,
                        };
                        home.run(HomeWork::Card {
                            revision,
                            act,
                            typed: vec![],
                        });
                    }
                });
                if card.focus.as_ref() == Some(&row.id) {
                    menu.connect_map(|menu| {
                        menu.grab_focus();
                    });
                }
                part.append(&menu);
            }
            if let Some(heading) = &row.heading {
                part.append(&label(heading));
            }
            if let Some(action) = &row.action {
                let title = label(&action.label);
                title.set_selectable(false);
                let open = gtk::Button::builder().child(&title).css_classes(["flat"]).build();
                let action = action.clone();
                self.on_click(&open, move |home| home.activate_home_action(action.clone(), None));
                part.append(&open);
            }
            if row.tick.is_none() {
                if let Some(title) = &row.title {
                    part.append(&label(title));
                }
                for detail in &row.details {
                    part.append(&dim(detail));
                }
            }
            if let Some(tick) = row.tick {
                let home = Rc::downgrade(self);
                let control = check(row, tick, move |act| {
                    if let Some(home) = home.upgrade() {
                        home.run(HomeWork::Card {
                            revision,
                            act,
                            typed: vec![],
                        });
                    }
                });
                if !self.busy.get() && card.focus.as_ref() == Some(&row.id) {
                    let weak = control.downgrade();
                    glib::idle_add_local_once(move || {
                        if let Some(control) = weak.upgrade()
                            && control.is_mapped()
                        {
                            control.grab_focus();
                        }
                    });
                }
                part.append(&control);
            }
        }
        for shown in &card.buttons {
            if let Some(CardAsk::Save { file, help }) = &shown.ask {
                let save = button(&shown.label, true);
                save.set_sensitive(shown.enabled);
                save.set_halign(gtk::Align::Start);
                save.set_tooltip_text(Some(help));
                save.update_property(&[gtk::accessible::Property::Description(help)]);
                let name = format!("{}.{}", file.basename, file.extension);
                let button = shown.role;
                let revision = card.revision;
                self.on_click(&save, move |home| {
                    home.save(name.clone(), move |file, _| HomeWork::Card {
                        revision,
                        act: CardAct::Press {
                            button,
                            file: Some(file),
                        },
                        typed: vec![],
                    });
                });
                part.append(&save);
            }
        }
        part
    }

    pub(super) fn preparing_card(&self) -> bool {
        self.job
            .borrow()
            .as_ref()
            .is_some_and(|job| job.running && matches!(job.result, Some(HomeResult::Card { .. })))
    }

    pub(super) fn card_progress(&self, job: &HomeJobState) {
        if let Some(HomeResult::Card { card }) = &job.result
            && let Some(sheet) = self.library.card.borrow().as_ref()
            && sheet.base.get() == card.base
        {
            // The engine is still working from these rows. Keep the live inputs.
            sheet.error.remove_css_class("error");
            sheet.error.set_label(&job.status);
            sheet.error.set_visible(true);
            sheet
                .error
                .announce(&job.status, gtk::AccessibleAnnouncementPriority::Medium);
        }
    }

    pub(super) fn dismiss_card(&self) {
        let sheet = self.library.card.take();
        if let Some(sheet) = sheet {
            sheet.dialog.force_close();
        }
    }

    pub(super) fn pick_local_file(
        self: &Rc<Self>,
        title: &str,
        extensions: &[String],
        answer: impl FnOnce(&Rc<Home>, String) + 'static,
    ) {
        let filter = crate::settings::files_named(extensions);
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let picker = gtk::FileDialog::builder()
            .title(title.trim_end_matches('…'))
            .filters(&filters)
            .default_filter(&filter)
            .build();
        let weak = Rc::downgrade(self);
        let source = self.library.source_generation.get();
        picker.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            if let Some(home) = weak.upgrade()
                && source == home.library.source_generation.get()
                && let Some(path) = result.ok().and_then(crate::local_path)
                && home.window.is_visible()
            {
                answer(&home, path);
            }
        });
    }

    pub(super) fn choose_merge(self: &Rc<Self>, title: &str, extensions: &[String]) {
        self.pick_local_file(title, extensions, |home, path| {
            home.change_library(HomeLibraryChange::ReadMerge { path })
        });
    }

    pub(super) fn show_card(self: &Rc<Self>, card: HomeCard) {
        let current = self.library.card.borrow().clone();
        // What was filled in to get here is done.
        let from = self.library.saving.take();
        if let Some((dialog, error)) = from {
            if current.as_ref().is_some_and(|sheet| sheet.dialog == dialog) {
                self.library.saving.replace(Some((dialog, error)));
            } else {
                dialog.force_close();
            }
        }
        if let Some(sheet) = current {
            sheet.draw(self, card);
        } else {
            let sheet = Sheet::new(self);
            sheet.draw(self, card);
            self.library.card.replace(Some(sheet.clone()));
            sheet.dialog.present(Some(&self.window));
        }
    }
}

impl Sheet {
    fn new(home: &Rc<Home>) -> Rc<Self> {
        let dialog = adw::Dialog::builder().content_width(660).content_height(540).build();
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        let cancel = button("", false);
        let apply = button("", true);
        let actions = buttons();
        actions.set_halign(gtk::Align::Start);
        let heading = label("");
        heading.add_css_class("heading");
        let error = label("");
        error.add_css_class("error");
        error.set_visible(false);
        let message = label("");
        let body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        body.set_margin_start(design::GAP_GROUP);
        body.set_margin_end(design::GAP_GROUP);
        body.set_margin_bottom(design::GAP_GROUP);
        // Long file names need the full width below the buttons.
        header.set_title_widget(Some(&gtk::Label::new(None)));
        body.append(&heading);
        body.append(&error);
        body.append(&message);
        let rows = gio::ListStore::new::<glib::BoxedAnyObject>();
        let factory = gtk::SignalListItemFactory::new();
        let list = gtk::ListView::new(Some(gtk::NoSelection::new(Some(rows.clone()))), Some(factory.clone()));
        list.set_tab_behavior(gtk::ListTabBehavior::Item);
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        body.append(&scroll);
        body.append(&actions);
        header.pack_start(&cancel);
        // The button itself says whether the choice can be used.
        let main = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        main.append(&apply);
        header.pack_end(&main);
        view.add_top_bar(&header);
        view.set_content(Some(&body));
        dialog.set_child(Some(&view));
        // While preparing, the list keeps its keyboard and accepts edits.
        for part in [actions.upcast_ref::<gtk::Widget>(), main.upcast_ref()] {
            dialog
                .bind_property("can-close", part, "sensitive")
                .sync_create()
                .build();
        }
        let sheet = Rc::new(Self {
            dialog,
            apply,
            cancel,
            actions,
            heading,
            message,
            error,
            list,
            rows,
            scroll,
            base: Cell::default(),
            revision: Cell::default(),
            lost: RefCell::default(),
            focus: RefCell::default(),
            pressed: Cell::default(),
            typed: RefCell::default(),
        });
        let weak = Rc::downgrade(&sheet);
        let owner = Rc::downgrade(home);
        factory.connect_bind(move |_, obj| {
            if let Some(item) = obj.downcast_ref::<gtk::ListItem>()
                && let Some(data) = item.item().and_downcast::<glib::BoxedAnyObject>()
                && let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade())
            {
                item.set_focusable(false);
                item.set_activatable(false);
                item.set_child(Some(&sheet.row(&home, &data.borrow::<CardRow>())));
            }
        });
        factory.connect_unbind(|_, obj| {
            if let Some(item) = obj.downcast_ref::<gtk::ListItem>() {
                item.set_child(None::<&gtk::Widget>);
            }
        });
        let weak = Rc::downgrade(&sheet);
        home.on_click(&sheet.apply, move |home| {
            if let Some(sheet) = weak.upgrade() {
                sheet.press(home, CardRole::Main, None);
            }
        });
        let weak = sheet.dialog.downgrade();
        let owner = Rc::downgrade(home);
        sheet.cancel.connect_clicked(move |_| {
            let (Some(dialog), Some(home)) = (weak.upgrade(), owner.upgrade()) else {
                return;
            };
            if dialog.can_close() {
                dialog.close();
            } else if let Some(stop) = home.cancel_job.take() {
                let _ = stop.send(());
            }
        });
        let owner = Rc::downgrade(home);
        sheet.dialog.connect_closed(move |dialog| {
            if let Some(home) = owner.upgrade() {
                let closed = home.library.card.borrow_mut().take_if(|s| s.dialog == *dialog);
                if closed.is_some() && !home.busy.get() {
                    home.resume_files();
                }
            }
        });
        sheet
    }

    fn press(&self, home: &Rc<Home>, button: CardRole, file: Option<String>) {
        self.answer(home, CardAct::Press { button, file });
    }

    fn answer(&self, home: &Rc<Home>, act: CardAct) {
        let pressing = matches!(act, CardAct::Press { .. });
        if !self.dialog.can_close() {
            if pressing || !home.preparing_card() {
                return;
            }
            if let Some(stop) = home.cancel_job.take() {
                let _ = stop.send(());
            }
        }
        self.pressed.set(pressing);
        self.error.set_visible(false);
        let typed = self.typed.borrow().clone();
        let typed = typed.into_iter().map(|(row, text)| CardTyped { row, text });
        let work = HomeWork::Card {
            revision: if pressing { self.revision.get() } else { self.base.get() },
            act,
            typed: typed.collect(),
        };
        home.save_from(self.dialog.clone(), self.error.clone(), work);
    }

    /// Give `widget` the keyboard if this row is to have it.
    fn focus_row(&self, id: &str, widget: &impl IsA<gtk::Widget>) {
        if self.focus.borrow().as_deref() != Some(id) {
            return;
        }
        self.focus.take();
        let target = widget.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(widget) = target.upgrade()
                && widget.is_mapped()
            {
                widget.grab_focus();
            }
        });
    }

    fn row(self: &Rc<Self>, home: &Rc<Home>, row: &CardRow) -> gtk::Widget {
        let part = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        part.set_margin_top(design::GAP_RELATED);
        part.set_margin_bottom(design::GAP_RELATED);
        if let Some(heading) = &row.heading {
            let heading = label(heading);
            heading.add_css_class("heading");
            part.append(&heading);
        }
        if let Some(tick) = row.tick {
            let (weak, owner) = (Rc::downgrade(self), Rc::downgrade(home));
            let check = check(row, tick, move |act| {
                if let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade()) {
                    sheet.answer(&home, act);
                }
            });
            if tick.enabled && row.input.is_none() {
                self.focus_row(&row.id, &check);
            }
            part.append(&check);
        } else if let Some(title) = &row.title {
            part.append(&label(title));
        }
        if row.line.is_none() {
            for text in &row.details {
                part.append(&dim(text));
            }
        }
        if let Some(input) = &row.input {
            let typed = self.typed.borrow().get(&row.id).cloned();
            let entry = gtk::Entry::builder()
                .placeholder_text(&input.label)
                .text(typed.as_ref().unwrap_or(&input.value))
                .activates_default(true)
                .build();
            entry.update_property(&[gtk::accessible::Property::Label(&input.label)]);
            self.focus_row(&row.id, &entry);
            let (weak, owner, id, tick) = (Rc::downgrade(self), Rc::downgrade(home), row.id.clone(), row.tick);
            entry.connect_changed(move |entry| {
                if let Some(sheet) = weak.upgrade() {
                    sheet.typed.borrow_mut().insert(id.clone(), entry.text().into());
                    if let (Some(home), Some(tick)) = (owner.upgrade(), tick)
                        && home.preparing_card()
                        && home.cancel_job.borrow().is_some()
                    {
                        sheet.answer(
                            &home,
                            CardAct::Set {
                                row: id.clone(),
                                on: tick.on,
                            },
                        );
                    }
                }
            });
            part.append(&entry);
        }
        if let Some(more) = &row.more {
            let name = format!("{} {}", more.label, row.title.as_deref().unwrap_or_default());
            let disclosure = gtk::Expander::new(Some(&more.label));
            disclosure.update_property(&[gtk::accessible::Property::Label(&name)]);
            let contents = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
            for line in more.lines.iter().flatten() {
                contents.append(&dim(line));
            }
            disclosure.set_child(Some(&contents));
            disclosure.set_expanded(more.lines.is_some());
            let (weak, owner, id) = (Rc::downgrade(self), Rc::downgrade(home), row.id.clone());
            disclosure.connect_expanded_notify(move |widget| {
                if let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade()) {
                    sheet.answer(
                        &home,
                        CardAct::Open {
                            row: id.clone(),
                            open: widget.is_expanded(),
                        },
                    );
                }
            });
            part.append(&disclosure);
        }
        if let Some(action) = row.action.clone() {
            let press = button(&action.label, false);
            press.set_halign(gtk::Align::Start);
            home.on_click(&press, move |home| home.activate_home_action(action.clone(), None));
            part.append(&press);
        }
        part.upcast()
    }

    /// A button other than the main one and Cancel.
    fn action(self: &Rc<Self>, home: &Rc<Home>, shown: CardButton) -> gtk::Button {
        let press = button(&shown.label, false);
        press.set_sensitive(shown.enabled);
        let weak = Rc::downgrade(self);
        home.on_click(&press, move |home| {
            let Some(sheet) = weak.upgrade() else { return };
            let Some(CardAsk::Open { extensions }) = &shown.ask else {
                return sheet.press(home, shown.role, None);
            };
            let (weak, revision, role) = (Rc::downgrade(&sheet), sheet.revision.get(), shown.role);
            home.pick_local_file(&shown.label, extensions, move |home, file| {
                if let Some(sheet) = weak.upgrade()
                    && revision == sheet.revision.get()
                {
                    sheet.press(home, role, Some(file));
                }
            });
        });
        press
    }

    fn draw(self: &Rc<Self>, home: &Rc<Home>, card: HomeCard) {
        self.base.set(card.base);
        self.revision.set(card.revision);
        self.typed.borrow_mut().retain(|id, text| {
            card.rows
                .iter()
                .any(|r| r.id == *id && r.input.as_ref().is_some_and(|input| input.value != *text))
        });
        self.error.set_visible(false);
        self.dialog.set_title(&card.heading);
        self.heading.set_label(&card.heading);
        self.message.set_visible(card.message.is_some());
        self.message.set_label(card.message.as_deref().unwrap_or_default());
        if let Some(message) = &card.message {
            self.message
                .announce(message, gtk::AccessibleAnnouncementPriority::High);
        }
        while let Some(widget) = self.actions.first_child() {
            self.actions.remove(&widget);
        }
        // A review can have only Cancel when everything is already in the project.
        let main = card.buttons.iter().any(|button| button.role == CardRole::Main);
        self.apply.set_visible(main);
        self.dialog.set_default_widget(main.then_some(&self.apply));
        self.lost.replace(
            card.buttons
                .iter()
                .filter_map(|b| Some((b.role, b.lost.clone()?)))
                .collect(),
        );
        for shown in card.buttons {
            match shown.role {
                CardRole::Main => {
                    self.apply.set_label(&shown.label);
                    self.apply.set_sensitive(shown.enabled);
                }
                CardRole::Cancel => self.cancel.set_label(&shown.label),
                CardRole::Back | CardRole::More => self.actions.append(&self.action(home, shown)),
            }
        }
        if self.pressed.take() {
            self.scroll.vadjustment().set_value(0.0);
        }
        let place = card.rows.iter().position(|row| Some(&row.id) == card.focus.as_ref());
        self.focus.replace(card.focus);
        self.update_rows(card.rows);
        if let Some(place) = place {
            self.list.scroll_to(place as u32, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn update_rows(&self, rows: Vec<CardRow>) {
        let before = self.rows.n_items() as usize;
        let same = |i: usize, row: &CardRow| {
            self.rows
                .item(i as u32)
                .and_downcast::<glib::BoxedAnyObject>()
                // The row that gets the keyboard is drawn again to take it.
                .is_some_and(|old| *old.borrow::<CardRow>() == *row && self.focus.borrow().as_ref() != Some(&row.id))
        };
        let start = rows
            .iter()
            .take(before)
            .enumerate()
            .take_while(|(i, row)| same(*i, row))
            .count();
        let end = rows
            .iter()
            .rev()
            .take(before - start)
            .take(rows.len() - start)
            .enumerate()
            .take_while(|(i, row)| same(before - 1 - i, row))
            .count();
        let added: Vec<_> = rows[start..rows.len() - end]
            .iter()
            .cloned()
            .map(glib::BoxedAnyObject::new)
            .collect();
        self.rows.splice(start as u32, (before - start - end) as u32, &added);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::home::{CardInput, CardMore, CardTick};

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn one_dialog_keeps_its_rows_from_answer_to_answer() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.Card")
            .flags(gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gio::Cancellable::NONE).unwrap();
        let home = IbisWindow::new(
            &app,
            Hooks {
                preview_reference: Box::new(|_, _| unreachable!()),
                open_picker: Box::new(|| unreachable!()),
                look_up: Box::new(|_, _| unreachable!()),
                use_library: Box::new(|_| unreachable!()),
                choose_library: Box::new(|_| unreachable!()),
            },
            &QuoteBar::default(),
        )
        .0;
        home.window.present();
        let tick = |id: usize, on| CardRow {
            id: id.to_string(),
            title: Some(format!("New work {id}")),
            tick: Some(CardTick { on, enabled: true }),
            more: Some(CardMore {
                label: "What this adds".into(),
                lines: None,
            }),
            ..Default::default()
        };
        let told = |id: &str, heading: Option<&str>, details: &[&str]| CardRow {
            id: id.into(),
            heading: heading.map(Into::into),
            details: details.iter().map(|text| (*text).into()).collect(),
            ..Default::default()
        };
        let role = |role, label: &str, enabled| CardButton {
            role,
            label: label.into(),
            lost: None,
            enabled,
            ask: None,
        };
        let mut rows = vec![told("clash-0", Some("Fen"), &["Clouds", "Mist"])];
        rows.extend((0..5000).map(|id| tick(id, true)));
        rows.push(told("yours-0", None, &["Reeds"]));
        let mut card = HomeCard {
            base: 1,
            revision: 1,
            heading: "Mira.bib".into(),
            message: None,
            focus: Some("0".into()),
            rows,
            buttons: vec![
                role(CardRole::Cancel, "Close", true),
                role(CardRole::Main, "Take these", true),
            ],
        };
        let mut review = card.clone();
        review.rows = vec![CardRow {
            line: Some(ibis_core::contract::home::HomeLineChange {
                before: "p. 8".into(),
                after: "p. 12".into(),
            }),
            details: vec!["Line 3".into()],
            ..tick(0, false)
        }];
        let mut save = role(CardRole::Main, "Save", false);
        save.ask = Some(CardAsk::Save {
            file: ibis_core::contract::home::HomeSave {
                basename: "draft-pages".into(),
                extension: "md".into(),
            },
            help: "Write a copy".into(),
        });
        review.buttons = vec![save];
        let inline = home.inline_card(&review);
        let check = inline
            .first_child()
            .unwrap()
            .next_sibling()
            .and_downcast::<gtk::CheckButton>()
            .unwrap();
        assert!(!check.is_active());
        let text = check.child().and_downcast::<gtk::Label>().unwrap();
        assert!(text.text().contains("− p. 8\n+ p. 12\nLine 3"));
        let save = inline.last_child().unwrap();
        assert!(!save.is_sensitive());
        assert_eq!(save.tooltip_text().as_deref(), Some("Write a copy"));
        review.buttons.clear();
        review.rows = vec![CardRow {
            id: "filter".into(),
            choice: Some(ibis_core::contract::home::CardChoice {
                options: vec!["All".into(), "Only comments".into()],
                selected: 1,
            }),
            ..Default::default()
        }];
        let page = home.inline_card(&review);
        let menu = page.last_child().and_downcast::<gtk::DropDown>().unwrap();
        assert_eq!(menu.selected(), 1);
        home.show_card(card.clone());
        let sheet = home.library.card.borrow().clone().unwrap();
        let mut unchanged = card.clone();
        unchanged.buttons.retain(|button| button.role != CardRole::Main);
        home.show_card(unchanged);
        assert!(!sheet.apply.is_visible());
        assert!(sheet.dialog.default_widget().is_none());
        home.show_card(card.clone());
        assert!(sheet.apply.is_visible());
        assert_eq!(sheet.dialog.default_widget(), Some(sheet.apply.clone().upcast()));
        assert_eq!(sheet.rows.n_items(), 5002);
        let row = |i| sheet.rows.item(i).and_downcast::<glib::BoxedAnyObject>().unwrap();
        let last = row(5000);
        let check = sheet.row(&home, &last.borrow::<CardRow>()).first_child().unwrap();
        let check = check.downcast::<gtk::CheckButton>().unwrap();
        assert!(check.is_active() && check.is_sensitive());
        // Opened, a row keeps the others and shows its lines.
        card.revision = 2;
        card.rows[1] = CardRow {
            more: Some(CardMore {
                label: "What this adds".into(),
                lines: Some(vec!["Publisher: Fen".into()]),
            }),
            ..tick(0, false)
        };
        home.show_card(card.clone());
        assert_eq!(last, row(5000));
        let part = sheet.row(&home, &row(1).borrow::<CardRow>());
        let disclosure = part.last_child().unwrap().downcast::<gtk::Expander>().unwrap();
        assert!(disclosure.is_expanded());
        // Another page of the same card, with a field to type in.
        card.revision = 3;
        card.rows.truncate(1);
        card.rows.push(CardRow {
            input: Some(CardInput {
                label: "Title".into(),
                value: String::new(),
            }),
            ..tick(1, true)
        });
        card.buttons.push(role(CardRole::Back, "Back", true));
        card.buttons[1].enabled = false;
        home.show_card(card.clone());
        assert_eq!((sheet.revision.get(), sheet.rows.n_items()), (3, 2));
        assert!(!sheet.apply.is_sensitive() && sheet.actions.first_child().is_some());
        let part = sheet.row(&home, &row(1).borrow::<CardRow>());
        let input = part.observe_children().item(1);
        let entry = input.and_downcast::<gtk::Entry>().unwrap();
        entry.set_text("Typed here");
        assert_eq!(sheet.typed.borrow()["1"], "Typed here");
        sheet.dialog.set_can_close(false);
        home.card_progress(&HomeJobState {
            id: 42,
            running: true,
            cancellable: true,
            opened_document: None,
            status: "Looking up".into(),
            result: Some(HomeResult::Card { card: Box::new(card) }),
        });
        assert!(sheet.list.is_sensitive() && !sheet.actions.is_sensitive());
        assert_eq!(entry.text(), "Typed here");
        assert_eq!(sheet.error.text(), "Looking up");
        sheet.dialog.set_can_close(true);
        let source = home.library.source_generation.get();
        home.forget_library();
        assert_ne!(source, home.library.source_generation.get());
        assert!(home.library.card.borrow().is_none());
        home.window.destroy();
    }
}
