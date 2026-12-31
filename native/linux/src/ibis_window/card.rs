//! The engine's card, drawn once for every kind. The dialog, its rows and its
//! place stay while the engine answers.
mod delivery;

use super::*;
use crate::picker::rows::runs_markup;
use ibis_core::contract::home::{
    CardAct, CardAsk, CardButton, CardRole, CardRow, CardTick, CardTyped, HomeCard, HomeLibraryChange,
};

pub(super) struct Sheet {
    dialog: adw::Dialog,
    sharing: bool,
    live: Option<Rc<dyn Fn() -> bool>>,
    return_focus: RefCell<Option<gtk::Widget>>,
    error: gtk::Label,
    message: gtk::Label,
    heading: gtk::Label,
    apply: adw::Bin,
    cancel: gtk::Button,
    actions: adw::WrapBox,
    list: gtk::ListView,
    rows: gio::ListStore,
    scroll: gtk::ScrolledWindow,
    base: Cell<u64>,
    revision: Cell<u64>,
    lost: RefCell<Vec<(CardRole, String)>>,
    /// The row that takes the keyboard once it is drawn.
    focus: RefCell<Option<String>>,
    controls: RefCell<std::collections::HashMap<String, glib::WeakRef<gtk::Widget>>>,
    drawing: Cell<bool>,
    /// A button was pressed, so the answer starts at its top.
    pressed: Cell<bool>,
    /// What was typed since the last answer.
    typed: RefCell<std::collections::BTreeMap<String, String>>,
}

fn card_heading(text: &str, style: &str) -> gtk::Label {
    let heading = label(text);
    heading.set_accessible_role(gtk::AccessibleRole::Heading);
    heading.add_css_class(style);
    heading
}

fn check(row: &CardRow, tick: CardTick, live: bool, answer: impl Fn(CardAct) + 'static) -> gtk::CheckButton {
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
        let on = check.is_active();
        if live || on != tick.on {
            if !live {
                check.set_active(tick.on);
            }
            answer(CardAct::Set { row: id.clone(), on });
        }
    });
    check
}

impl Home {
    pub(super) fn share_lost(&self) -> bool {
        self.library
            .card
            .borrow()
            .as_ref()
            .is_some_and(|s| s.sharing && s.rows.n_items() != 0 && !s.connected())
    }

    pub(super) fn sharing(&self) -> bool {
        self.library.card.borrow().as_ref().is_some_and(|sheet| sheet.sharing)
    }

    fn lost_message(&self, work: &HomeWork) -> Option<String> {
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
        Some(sheet.lost.borrow().iter().find(|(role, _)| role == button)?.1.clone())
    }

    pub(super) fn lost_card(&self, work: &HomeWork) -> Option<String> {
        let lost = self.lost_message(work)?;
        self.library.saving.take();
        self.dismiss_card();
        self.library.stale.set(true);
        self.overview_stale.set(true);
        Some(lost)
    }

    pub(super) fn share_error(&self, work: &HomeWork, message: String, disconnected: bool) {
        let lost = self.lost_message(work);
        if disconnected || lost.is_some() {
            self.library
                .saves
                .borrow_mut()
                .retain(|(_, _, work)| !matches!(work, HomeWork::Card { .. }));
            let message = lost.filter(|_| disconnected).unwrap_or(message);
            self.share_report(&message, None);
        } else if let Some(sheet) = self.library.card.borrow().as_ref() {
            // No delivery can be made from an earlier preview.
            sheet.hide_actions();
            sheet.list.set_sensitive(true);
            sheet.error.add_css_class("error");
            sheet_problem(&sheet.error, &message);
        }
    }

    pub(super) fn share_report(&self, message: &str, link: Option<&str>) {
        if let Some(sheet) = self.library.card.borrow().as_ref() {
            sheet.hide_actions();
            crate::forms::set_working(&sheet.dialog, false);
            sheet.rows.remove_all();
            sheet.return_focus.take();
            sheet.message.set_visible(true);
            sheet.message.set_label(message);
            sheet.error.set_visible(false);
            if let Some(link) = link
                && self.model.borrow().is_some()
            {
                let open = gtk::LinkButton::with_label(link, &word("send-open"));
                sheet.actions.append(&open);
                sheet.dialog.set_focus(Some(&open));
            } else {
                sheet.dialog.set_focus(Some(&sheet.cancel));
            }
            sheet
                .message
                .announce(message, gtk::AccessibleAnnouncementPriority::High);
        }
    }

    pub(super) fn inline_card(self: &Rc<Self>, card: &HomeCard) -> gtk::Box {
        let part = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        part.set_css_classes(&["card", "ibis-state-card"]);
        part.append(&card_heading(&card.heading, "title-3"));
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
                part.append(&card_heading(heading, "heading"));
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
                let control = check(row, tick, false, move |act| {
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
            if !sheet.sharing {
                sheet
                    .error
                    .announce(&job.status, gtk::AccessibleAnnouncementPriority::Medium);
            }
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
                && let Some(path) = result.ok().and_then(crate::local_path)
                && home.window.is_visible()
                && home.still_shows(source)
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

    pub(super) fn show_card(self: &Rc<Self>, card: HomeCard, sharing: bool) {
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
            let sheet = Sheet::new(self, sharing);
            sheet.draw(self, card);
            self.library.card.replace(Some(sheet.clone()));
            sheet.dialog.present(Some(&self.window));
        }
    }
}

impl Sheet {
    fn new(home: &Rc<Home>, sharing: bool) -> Rc<Self> {
        let dialog = adw::Dialog::builder().content_width(660).content_height(540).build();
        let view = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        let cancel = button("", false);
        let apply = adw::Bin::new();
        let actions = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .build();
        actions.set_halign(gtk::Align::Start);
        let heading = card_heading("", "title-3");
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
        // Its rows take no focus themselves, so Tab goes from control to control through all of them.
        list.set_tab_behavior(gtk::ListTabBehavior::All);
        let scroll = gtk::ScrolledWindow::builder()
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&list)
            .build();
        body.append(&scroll);
        body.append(&actions);
        header.pack_start(&cancel);
        header.pack_end(&apply);
        view.add_top_bar(&header);
        view.set_content(Some(&body));
        dialog.set_child(Some(&view));
        // While preparing, the list keeps its keyboard and accepts edits.
        for part in [actions.upcast_ref::<gtk::Widget>(), apply.upcast_ref()] {
            dialog
                .bind_property("can-close", part, "sensitive")
                .sync_create()
                .build();
        }
        let sheet = Rc::new(Self {
            dialog,
            sharing,
            live: home.process.borrow().as_ref().map(Process::live),
            return_focus: RefCell::default(),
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
            controls: RefCell::default(),
            drawing: Cell::default(),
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
        // Tab from outside asks for a row that a scrolled list hasn't drawn, so its frame gets
        // the keyboard. The first row with a control is the one that was meant.
        let entered = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(&sheet);
        entered.connect_is_focus_notify(move |entered| {
            if entered.is_focus()
                && let Some(sheet) = weak.upgrade()
            {
                sheet.enter();
            }
        });
        sheet.scroll.add_controller(entered);
        let weak = sheet.dialog.downgrade();
        sheet.cancel.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                crate::forms::cancel(&dialog);
            }
        });
        let owner = Rc::downgrade(home);
        sheet.dialog.connect_close_attempt(move |dialog| {
            let Some(home) = owner.upgrade().filter(|_| crate::forms::working(dialog)) else {
                return;
            };
            if sharing && home.library.card.borrow().as_ref().is_some_and(|s| !s.pressed.get()) {
                home.library.saves.borrow_mut().retain(|(d, _, _)| d != dialog);
                home.library.saving.take();
                home.dismiss_card();
            }
            if let Some(stop) = home.cancel_job.take() {
                let _ = stop.send(());
            }
        });
        let owner = Rc::downgrade(home);
        sheet.dialog.connect_closed(move |dialog| {
            if let Some(home) = owner.upgrade() {
                let closed = home.library.card.borrow_mut().take_if(|s| s.dialog == *dialog);
                if let Some(sheet) = closed
                    && !home.busy.get()
                {
                    if sheet.sharing {
                        home.end(home.section.get());
                    } else {
                        home.resume_files();
                        home.show_pending_share();
                    }
                }
            }
        });
        sheet
    }

    fn connected(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live())
    }

    fn press(&self, home: &Rc<Home>, revision: u64, button: CardRole, file: Option<String>) {
        if self.revision.get() == revision && !crate::forms::working(&self.dialog) && self.dialog.is_mapped() {
            self.answer(home, CardAct::Press { button, file });
        }
    }

    fn answer(&self, home: &Rc<Home>, act: CardAct) {
        let pressing = matches!(act, CardAct::Press { .. });
        if crate::forms::working(&self.dialog) {
            let editing = if self.sharing {
                !self.pressed.get()
            } else {
                home.preparing_card()
            };
            if pressing || !editing {
                return;
            }
            if let Some(stop) = home.cancel_job.take() {
                let _ = stop.send(());
            }
        }
        self.pressed.set(pressing);
        if self.sharing && pressing {
            self.return_focus.replace(self.dialog.focus());
            self.list.set_sensitive(false);
        }
        if !self.sharing || !pressing {
            self.error.set_visible(false);
        }
        let typed = self.typed.borrow().clone();
        let typed = typed.into_iter().map(|(row, text)| CardTyped { row, text });
        let work = HomeWork::Card {
            revision: if pressing { self.revision.get() } else { self.base.get() },
            act,
            typed: typed.collect(),
        };
        home.save_from(self.dialog.clone(), self.error.clone(), work);
    }

    /// Give the keyboard to the first row that has a control.
    fn enter(self: &Rc<Self>) {
        let first = (0..self.rows.n_items()).find_map(|place| {
            let data = self.rows.item(place).and_downcast::<glib::BoxedAnyObject>()?;
            let row = data.borrow::<CardRow>();
            (row.tick.is_some() || row.choice.is_some() || row.input.is_some()).then(|| (place, row.id.clone()))
        });
        let Some((place, id)) = first else { return };
        self.list.scroll_to(place, gtk::ListScrollFlags::NONE, None);
        // The list draws the row in one of its next frames.
        let sheet = Rc::downgrade(self);
        self.scroll.add_tick_callback(move |scroll, _| {
            let Some(sheet) = sheet.upgrade().filter(|_| scroll.is_focus()) else {
                return glib::ControlFlow::Break;
            };
            let control = sheet.controls.borrow().get(&id).and_then(glib::WeakRef::upgrade);
            if let Some(control) = control.filter(|control| control.is_mapped()) {
                control.grab_focus();
            }
            glib::ControlFlow::Continue
        });
    }

    /// Give `widget` the keyboard if this row is to have it.
    fn focus_row(&self, id: &str, widget: &impl IsA<gtk::Widget>) {
        self.controls
            .borrow_mut()
            .insert(id.into(), widget.as_ref().downgrade());
        if self.focus.borrow().as_deref() != Some(id) {
            return;
        }
        self.focus.take();
        // ListView can bind the row before its dialog is mapped.
        widget.add_tick_callback(|target, _| {
            if !crate::redraw::active(target) {
                target.grab_focus();
            }
            glib::ControlFlow::Break
        });
    }

    fn row(self: &Rc<Self>, home: &Rc<Home>, row: &CardRow) -> gtk::Widget {
        let part = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        part.set_margin_top(design::GAP_RELATED);
        part.set_margin_bottom(design::GAP_RELATED);
        if let Some(heading) = &row.heading {
            part.append(&card_heading(heading, "heading"));
        }
        let decisions = row.more.as_ref().map(|_| {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
            part.append(&line);
            line
        });
        let title_row = decisions.as_ref().unwrap_or(&part);
        if let Some(tick) = row.tick {
            let (weak, owner) = (Rc::downgrade(self), Rc::downgrade(home));
            let check = check(row, tick, self.sharing, move |act| {
                if let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade()) {
                    sheet.answer(&home, act);
                }
            });
            if tick.enabled && row.input.is_none() {
                self.focus_row(&row.id, &check);
            }
            check.set_hexpand(true);
            title_row.append(&check);
        } else if let Some(choice) = &row.choice {
            let names: Vec<_> = choice.options.iter().map(String::as_str).collect();
            let title = row.title.as_deref().unwrap_or_default();
            let menu = adw::ComboRow::builder()
                .title(title)
                .use_markup(false)
                .use_subtitle(true)
                .build();
            crate::redraw::choices(&menu, &names, choice.selected as u32);
            menu.upcast_ref::<gtk::Widget>()
                .update_property(&[gtk::accessible::Property::Label(title)]);
            let group = adw::PreferencesGroup::new();
            group.add(&menu);
            part.append(&group);
            self.focus_row(&row.id, &menu);
            let (weak, owner, id) = (Rc::downgrade(self), Rc::downgrade(home), row.id.clone());
            menu.connect_selected_notify(move |menu| {
                if let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade())
                    && !sheet.drawing.get()
                    && menu.is_mapped()
                    && menu.selected() != gtk::INVALID_LIST_POSITION
                {
                    sheet.answer(
                        &home,
                        CardAct::Choose {
                            row: id.clone(),
                            option: menu.selected() as usize,
                        },
                    );
                }
            });
        } else if let Some(title) = &row.title {
            title_row.append(&label(title));
        }
        if row.line.is_none() {
            for text in &row.details {
                let line = dim(text);
                if let Some(preview) = &row.preview {
                    line.set_selectable(preview.selectable);
                    if let Some(runs) = preview.styled.iter().find(|runs| runs.iter().map(|run| run.text.as_str()).collect::<String>() == *text) {
                        line.set_markup(&runs_markup(runs.iter()));
                    }
                    if preview.monospaced {
                        line.add_css_class("monospace");
                    }
                }
                part.append(&line);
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
            crate::forms::watch(&entry);
            let (weak, owner, id, tick) = (Rc::downgrade(self), Rc::downgrade(home), row.id.clone(), row.tick);
            let base = self.base.get();
            entry.connect_changed(move |entry| {
                if let Some(sheet) = weak.upgrade().filter(|sheet| sheet.base.get() == base) {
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
            let disclosure = gtk::ToggleButton::with_label(&more.label);
            disclosure.add_css_class("flat");
            disclosure.set_valign(gtk::Align::Center);
            disclosure.update_property(&[gtk::accessible::Property::Label(&name)]);
            disclosure.set_active(more.lines.is_some());
            title_row.append(&disclosure);
            for line in more.lines.iter().flatten() {
                part.append(&dim(line));
            }
            let (weak, owner, id) = (Rc::downgrade(self), Rc::downgrade(home), row.id.clone());
            disclosure.connect_toggled(move |widget| {
                if let (Some(sheet), Some(home)) = (weak.upgrade(), owner.upgrade()) {
                    sheet.answer(
                        &home,
                        CardAct::Open {
                            row: id.clone(),
                            open: widget.is_active(),
                        },
                    );
                }
            });
        }
        if let Some(action) = row.action.clone() {
            let press = button(&action.label, false);
            press.set_halign(gtk::Align::Start);
            home.on_click(&press, move |home| home.activate_home_action(action.clone(), None));
            part.append(&press);
        }
        part.upcast()
    }

    fn hide_actions(&self) {
        self.dialog.set_default_widget(gtk::Widget::NONE);
        self.apply.set_child(gtk::Widget::NONE);
        self.apply.set_visible(false);
        self.actions.remove_all();
    }

    /// Bind even the default button to this draw. Return can activate it after a redraw.
    fn action(self: &Rc<Self>, home: &Rc<Home>, shown: CardButton) -> gtk::Button {
        let revision = self.revision.get();
        let press = button(&shown.label, shown.role == CardRole::Main);
        if let Some(text) = press.child().and_downcast::<gtk::Label>() {
            text.set_ellipsize(gtk::pango::EllipsizeMode::None);
            text.set_wrap(true);
            text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        }
        press.set_sensitive(shown.enabled);
        let weak = Rc::downgrade(self);
        let owner = Rc::downgrade(home);
        press.connect_clicked(move |button| {
            let Some(home) = owner.upgrade().filter(|_| button.is_mapped() && button.is_sensitive()) else {
                return;
            };
            let Some(sheet) = weak.upgrade().filter(|s| s.revision.get() == revision) else {
                return;
            };
            let Some(CardAsk::Open { extensions }) = &shown.ask else {
                return sheet.press(&home, revision, shown.role, None);
            };
            let (weak, role) = (Rc::downgrade(&sheet), shown.role);
            home.pick_local_file(&shown.label, extensions, move |home, file| {
                if let Some(sheet) = weak.upgrade() {
                    sheet.press(home, revision, role, Some(file));
                }
            });
        });
        press
    }

    fn draw(self: &Rc<Self>, home: &Rc<Home>, card: HomeCard) {
        let replaced = self.base.replace(card.base) != card.base;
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
        self.return_focus.take();
        self.list.set_sensitive(true);
        self.hide_actions();
        self.lost.replace(
            card.buttons
                .iter()
                .filter_map(|b| Some((b.role, b.lost.clone()?)))
                .collect(),
        );
        for shown in card.buttons {
            match shown.role {
                CardRole::Main => {
                    let explicit = shown.explicit;
                    let main = self.action(home, shown);
                    self.apply.set_child(Some(&main));
                    self.apply.set_visible(true);
                    if !explicit {
                        self.dialog.set_default_widget(Some(&main));
                    }
                }
                CardRole::Cancel => self.cancel.set_label(&shown.label),
                CardRole::Back | CardRole::More | CardRole::Extra => self.actions.append(&self.action(home, shown)),
            }
        }
        let notice = if self.sharing {
            card.rows
                .iter()
                .flat_map(|row| &row.details)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            card.message.unwrap_or_default()
        };
        if !notice.is_empty() && self.dialog.is_mapped() {
            self.list.announce(&notice, gtk::AccessibleAnnouncementPriority::Medium);
        }
        let scroll = self.sharing.then(|| self.scroll.vadjustment().value());
        if self.pressed.take() && !self.sharing {
            self.scroll.vadjustment().set_value(0.0);
        }
        let place = card.rows.iter().position(|row| Some(&row.id) == card.focus.as_ref());
        self.drawing.set(true);
        if replaced {
            // Row numbers can name different scans now. Only the engine knows
            // which titles still belong, even when two rows look identical.
            self.typed.borrow_mut().clear();
            self.controls.borrow_mut().clear();
            self.rows.remove_all();
        }
        self.controls.borrow_mut().retain(|_, weak| weak.upgrade().is_some());
        let active = self.controls.borrow().iter().find_map(|(id, weak)| {
            let widget = weak.upgrade()?;
            crate::redraw::active(&widget).then(|| (id.clone(), widget))
        });
        self.focus.replace(card.focus);
        self.update_rows(card.rows, active);
        self.drawing.set(false);
        // An explicit transition can target an already bound row. Do not
        // force a second bind just to give that control the keyboard.
        let requested = self.focus.borrow().clone();
        if let Some(id) = requested
            && let Some(widget) = self.controls.borrow().get(&id).and_then(glib::WeakRef::upgrade)
            && widget.is_mapped()
        {
            self.focus.take();
            if !crate::redraw::active(&widget) {
                widget.grab_focus();
            }
        }
        if let Some(at) = scroll {
            // Splicing rows and focusing their replacement can both move the viewport.
            let revision = card.revision;
            let weak = Rc::downgrade(self);
            self.list.add_tick_callback(move |_, _| {
                if let Some(sheet) = weak.upgrade().filter(|s| s.revision.get() == revision) {
                    sheet.scroll.vadjustment().set_value(at);
                }
                glib::ControlFlow::Break
            });
        } else if let Some(place) = place {
            self.list.scroll_to(place as u32, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn update_rows(&self, rows: Vec<CardRow>, active: Option<(String, gtk::Widget)>) {
        let before = self.rows.n_items() as usize;
        let old = |i: usize| self.rows.item(i as u32).and_downcast::<glib::BoxedAnyObject>().unwrap();
        // Splice on either side of the interaction. One large splice can
        // unbind an unchanged control between two changed neighbours.
        if let Some((id, widget)) = active
            && let Some(i) = (0..before).find(|i| old(*i).borrow::<CardRow>().id == id)
            && let Some(j) = rows.iter().position(|row| row.id == id)
        {
            let stored = old(i);
            let mut last = stored.borrow_mut::<CardRow>();
            let next = &rows[j];
            if let Some(combo) = widget.downcast_ref::<adw::ComboRow>()
                && let Some(choice) = &next.choice
            {
                let names: Vec<_> = choice.options.iter().map(String::as_str).collect();
                crate::redraw::choices(combo, &names, choice.selected as u32);
                last.choice.clone_from(&next.choice);
            }
            // The press already drew this tick. A new box would lose the keyboard.
            if let Some(check) = widget.downcast_ref::<gtk::CheckButton>()
                && let (Some(was), Some(tick)) = (last.tick, next.tick)
                && self.sharing
                && was.enabled == tick.enabled
                && check.is_active() == tick.on
            {
                last.tick = next.tick;
            }
            if *last == *next {
                drop(last);
                self.focus.take();
                self.patch(i + 1, before - i - 1, &rows[j + 1..]);
                self.patch(0, i, &rows[..j]);
                return;
            }
        }
        self.patch(0, before, &rows);
    }

    fn patch(&self, offset: usize, before: usize, rows: &[CardRow]) {
        let same = |i: usize, row: &CardRow| {
            self.rows
                .item((offset + i) as u32)
                .and_downcast::<glib::BoxedAnyObject>()
                .is_some_and(|old| *old.borrow::<CardRow>() == *row)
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
        let removed = before - start - end;
        if removed != 0 || !added.is_empty() {
            self.rows.splice((offset + start) as u32, removed as u32, &added);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::home::{CardInput, CardMore, CardTick};

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn preparation_keeps_the_open_choice_between_changed_rows() {
        let (_app, home) = super::super::tests::new_home("org.ibiscite.Test.CardChoice");
        home.window.present();
        let show = |revision: u64, options: Vec<&str>| {
            let note = |id: &str| CardRow {
                id: id.into(),
                details: vec![revision.to_string()],
                ..Default::default()
            };
            home.show_card(
                HomeCard {
                    base: 1,
                    revision,
                    heading: "Share".into(),
                    message: None,
                    focus: Some("as".into()),
                    buttons: vec![],
                    rows: vec![
                        note("first"),
                        CardRow {
                            id: "as".into(),
                            title: Some("As".into()),
                            choice: Some(ibis_core::contract::home::CardChoice {
                                options: options.into_iter().map(String::from).collect(),
                                selected: 0,
                            }),
                            ..Default::default()
                        },
                        note("last"),
                    ],
                },
                true,
            );
        };
        show(1u64, vec!["List", "Citation"]);
        let sheet = home.library.card.borrow().clone().unwrap();
        let menu = || {
            sheet
                .controls
                .borrow()
                .get("as")?
                .upgrade()?
                .downcast::<adw::ComboRow>()
                .ok()
        };
        let context = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while menu().is_none_or(|row| !row.is_mapped()) {
            assert!(std::time::Instant::now() < deadline, "the card did not map");
            context.iteration(false);
        }
        let row = menu().unwrap();
        assert!(row.grab_focus());
        let keys = row
            .observe_controllers()
            .iter::<glib::Object>()
            .filter_map(|item| item.ok()?.downcast::<gtk::EventControllerKey>().ok())
            .find(|keys| keys.propagation_phase() == gtk::PropagationPhase::Capture)
            .unwrap();
        assert!(keys.emit_by_name::<bool>("key-pressed", &[&gdk::Key::space, &65u32, &gdk::ModifierType::empty()]));
        let open = || crate::redraw::popup(row.upcast_ref()).is_some();
        assert!(open());
        let model = row.model().unwrap();
        show(2, vec!["List", "Citation"]);
        assert_eq!(menu(), Some(row.clone()));
        assert_eq!(row.model(), Some(model.clone()));
        assert!(open());
        show(3, vec!["List", "Citation", "Text"]);
        assert_eq!(model.n_items(), 3);
        assert!(open());
        home.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn tab_reaches_every_control_of_a_card() {
        let (_app, home) = super::super::tests::new_home("org.ibiscite.Test.CardTab");
        home.window.present();
        let tick = Some(CardTick { on: true, enabled: true });
        let choice = |id: &str| CardRow {
            id: id.into(),
            title: Some(id.into()),
            choice: Some(ibis_core::contract::home::CardChoice {
                options: vec!["One".into(), "Two".into()],
                selected: 0,
            }),
            ..Default::default()
        };
        let told = |id: &str| CardRow {
            id: id.into(),
            details: vec!["Only words".into()],
            ..Default::default()
        };
        let ticked = |id: &str| CardRow {
            id: id.into(),
            title: Some(id.into()),
            tick,
            ..Default::default()
        };
        let mut rows = vec![told("intro"), choice("as"), told("note"), choice("style")];
        rows.push(CardRow {
            input: Some(CardInput {
                label: "Title".into(),
                value: String::new(),
            }),
            ..told("title")
        });
        // More rows than the card shows at once.
        rows.extend((0..30).map(|i| ticked(&format!("tick-{i}"))));
        rows.push(told("end"));
        let ids: Vec<_> = rows.iter().map(|row| row.id.clone()).collect();
        let card = HomeCard {
            base: 1,
            revision: 1,
            heading: "Share".into(),
            message: None,
            focus: Some("as".into()),
            rows,
            buttons: vec![],
        };
        home.show_card(card.clone(), true);
        let sheet = home.library.card.borrow().clone().unwrap();
        let active = || {
            let controls = sheet.controls.borrow();
            let found = controls
                .iter()
                .find(|(_, weak)| weak.upgrade().is_some_and(|widget| crate::redraw::active(&widget)));
            found.map(|(id, _)| id.clone())
        };
        let context = glib::MainContext::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while active().is_none() {
            assert!(std::time::Instant::now() < deadline, "the card did not take the keyboard");
            context.iteration(false);
        }
        let walk = |direction| {
            let (mut reached, mut steps) = (Vec::from_iter(active()), 0);
            while sheet.list.child_focus(direction) {
                // The list draws its next rows before the next press.
                let drawn = Rc::new(Cell::new(0));
                let frames = drawn.clone();
                sheet.list.add_tick_callback(move |_, _| {
                    frames.set(frames.get() + 1);
                    if frames.get() < 3 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
                });
                while drawn.get() < 3 {
                    context.iteration(true);
                }
                steps += 1;
                assert!(steps <= 3 * ids.len(), "{reached:?}");
                // Words that can be selected are a stop of their own.
                if let Some(now) = active().filter(|now| reached.last() != Some(now)) {
                    reached.push(now);
                }
            }
            reached
        };
        let mut wanted: Vec<_> = ids
            .iter()
            .filter(|id| !["intro", "note", "end"].contains(&id.as_str()))
            .cloned()
            .collect();
        assert_eq!(walk(gtk::DirectionType::TabForward), wanted);
        wanted.reverse();
        assert_eq!(walk(gtk::DirectionType::TabBackward), wanted);
        // Round the whole card and into the list again, as Tab goes.
        wanted.reverse();
        sheet.cancel.grab_focus();
        while !sheet.scroll.child_focus(gtk::DirectionType::TabForward) {
            assert!(std::time::Instant::now() < deadline, "the list took no Tab");
        }
        while sheet.scroll.is_focus() {
            assert!(std::time::Instant::now() < deadline, "the keyboard stayed on the frame");
            context.iteration(false);
        }
        assert_eq!(walk(gtk::DirectionType::TabForward), wanted);
        // A ticked box stays the same box, and keeps the keyboard.
        let check = sheet.controls.borrow()["tick-0"].upgrade().unwrap();
        let check = check.downcast::<gtk::CheckButton>().unwrap();
        check.grab_focus();
        check.set_active(false);
        let mut card = card;
        card.revision = 2;
        card.focus = Some("tick-0".into());
        for row in &mut card.rows {
            match row.id.as_str() {
                "tick-0" => row.tick.as_mut().unwrap().on = false,
                "end" => row.details = vec!["Other words".into()],
                _ => {}
            }
        }
        home.show_card(card, true);
        let until = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while std::time::Instant::now() < until {
            context.iteration(false);
        }
        assert!(crate::redraw::active(&check) && !check.is_active());
        home.window.destroy();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn one_dialog_keeps_its_rows_from_answer_to_answer() {
        let (_app, home) = super::super::tests::new_home("org.ibiscite.Test.Card");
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
            explicit: false,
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
        home.show_card(card.clone(), false);
        let sheet = home.library.card.borrow().clone().unwrap();
        // Acknowledging a PDF review must be deliberate, even on a reused dialog.
        let mut locked = card.clone();
        locked.buttons[1].explicit = true;
        let mut preview = told("SharePreview", None, &["Tides"]);
        preview.preview = Some(ibis_core::contract::home::CardPreview {
            first: 0,
            entries: 1,
            selectable: false,
            monospaced: false,
            styled: vec![],
            urls: false,
            filename: None,
            folder: false,
            cloud: false,
            save: None,
        });
        locked.rows = vec![preview.clone()];
        home.show_card(locked, false);
        assert!(sheet.dialog.default_widget().is_none());
        assert!(sheet.apply.child().unwrap().is_sensitive());
        let selectable = |row: &CardRow| {
            sheet
                .row(&home, row)
                .first_child()
                .and_downcast::<gtk::Label>()
                .unwrap()
                .is_selectable()
        };
        assert!(!selectable(&preview));
        preview.preview.as_mut().unwrap().selectable = true;
        assert!(selectable(&preview));
        let mut unchanged = card.clone();
        unchanged.buttons.retain(|button| button.role != CardRole::Main);
        home.show_card(unchanged, false);
        assert!(!sheet.apply.is_visible());
        assert!(sheet.dialog.default_widget().is_none());
        home.show_card(card.clone(), false);
        assert!(sheet.apply.is_visible());
        assert_eq!(sheet.dialog.default_widget(), sheet.apply.child());
        assert_eq!(sheet.rows.n_items(), 5002);
        let row = |i| sheet.rows.item(i).and_downcast::<glib::BoxedAnyObject>().unwrap();
        let last = row(5000);
        let part = sheet.row(&home, &last.borrow::<CardRow>());
        let line = part.first_child().and_downcast::<gtk::Box>().unwrap();
        let check = line.first_child().and_downcast::<gtk::CheckButton>().unwrap();
        assert!(check.is_active() && check.is_sensitive());
        let disclosure = line.last_child().and_downcast::<gtk::ToggleButton>().unwrap();
        assert!(!disclosure.is_active());
        assert_eq!(disclosure.label().as_deref(), Some("What this adds"));
        // Opened, a row keeps the others and shows its lines.
        card.revision = 2;
        card.rows[1] = CardRow {
            more: Some(CardMore {
                label: "What this adds".into(),
                lines: Some(vec!["Publisher: Fen".into()]),
            }),
            ..tick(0, false)
        };
        home.show_card(card.clone(), false);
        assert_eq!(last, row(5000));
        let part = sheet.row(&home, &row(1).borrow::<CardRow>());
        let line = part.first_child().and_downcast::<gtk::Box>().unwrap();
        assert!(
            !line
                .first_child()
                .and_downcast::<gtk::CheckButton>()
                .unwrap()
                .is_active()
        );
        assert!(
            line.last_child()
                .and_downcast::<gtk::ToggleButton>()
                .unwrap()
                .is_active()
        );
        assert_eq!(
            part.last_child().and_downcast::<gtk::Label>().unwrap().text(),
            "Publisher: Fen"
        );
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
        home.show_card(card.clone(), false);
        assert_eq!((sheet.revision.get(), sheet.rows.n_items()), (3, 2));
        assert!(!sheet.apply.child().unwrap().is_sensitive() && sheet.actions.first_child().is_some());
        let part = sheet.row(&home, &row(1).borrow::<CardRow>());
        let input = part.observe_children().item(1);
        let entry = input.and_downcast::<gtk::Entry>().unwrap();
        entry.set_text("Typed here");
        assert_eq!(sheet.typed.borrow()["1"], "Typed here");
        crate::forms::set_working(&sheet.dialog, true);
        home.card_progress(&HomeJobState {
            id: 42,
            running: true,
            cancellable: true,
            opened_document: None,
            status: "Looking up".into(),
            result: Some(HomeResult::Card { card: Box::new(card.clone()) }),
        });
        assert!(sheet.list.is_sensitive() && !sheet.actions.is_sensitive());
        assert_eq!(entry.text(), "Typed here");
        assert_eq!(sheet.error.text(), "Looking up");
        crate::forms::set_working(&sheet.dialog, false);
        let original = row(1);
        card.revision += 1;
        home.show_card(card.clone(), false);
        assert_eq!(sheet.typed.borrow()["1"], "Typed here");
        assert_eq!(original, row(1));
        card.base += 1;
        card.revision += 1;
        home.show_card(card, false);
        assert_ne!(original, row(1));
        entry.set_text("A late edit for the previous scan");
        assert!(sheet.typed.borrow().is_empty());
        home.queue_files(ibis_core::contract::home::HomeLibraryChange::DropFiles {
            paths: vec!["invented.bib".into()],
        });
        assert_eq!(home.library.pending.borrow().len(), 1);
        let source = home.library.source_generation.get();
        home.forget_library();
        assert_ne!(source, home.library.source_generation.get());
        assert!(home.library.card.borrow().is_none());
        assert!(home.next_files().is_none());
        home.window.destroy();
    }
}
