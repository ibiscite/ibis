//! The commands and menus, and what each one does.

use super::*;
use ibis_core::contract::picker::{PickerHighlights, PickerReading, PickerReadingTurn};

/// Names the reading view, so a turned part replaces the one on screen.
const READING: &str = "ibis-reading";

/// A lookup as the pressed screen offers it. It is taken at the press, because a later screen can name another text.
pub(super) fn pressed_lookup(action: &PickerAction) -> Option<PickerIntent> {
    let intent = action.intent.as_deref().filter(|_| action.enabled)?;
    matches!(intent, PickerIntent::Online { .. }).then(|| intent.clone())
}

/// What a command pressed before its screen came does on that screen. A lookup's text wasn't seen at the press,
/// so it is shown first.
pub(super) fn late_intent(action: &PickerAction) -> Option<PickerIntent> {
    let mut intent = action.intent.as_deref().filter(|_| action.enabled)?.clone();
    if let PickerIntent::Online { sends, .. } = &mut intent {
        *sends = None;
    }
    Some(intent)
}

impl Picker {
    pub(super) fn toggle_commands(self: &Rc<Self>, mouse: bool) {
        if self.practice.get() {
            return;
        }
        let target = self.focused_citation();
        self.format.dismiss();
        self.close_details();
        self.search.grab_focus_without_selecting();
        self.enqueue(Input::RecordUse(Some(PickerActionId::Actions), mouse));
        if self.palette.borrow().is_some() {
            self.enqueue(Input::Edit(PickerIntent::ClosePalette));
        } else {
            // Commands start with an empty Search. What is typed from here on looks for a command.
            self.applying_query.set(true);
            self.search.set_text("");
            self.applying_query.set(false);
            self.search_for(PickerIntent::OpenPalette { target });
        }
    }

    /// Right-click, Shift+F10 or the Menu key: highlight the row, then its menu opens on the reply.
    pub(super) fn open_row_menu(self: &Rc<Self>, row: &gtk::ListBoxRow) {
        if self.practice.get() || self.palette.borrow().is_some() {
            return;
        }
        let Some(item) = self.row_id(row) else {
            return;
        };
        if !self.row_menus.borrow().iter().any(|menu| menu.items.contains(&item)) {
            return;
        }
        if self.row_menu_target.borrow().as_ref() != Some(&item) {
            self.enqueue(Input::Edit(PickerIntent::Highlight { item: item.clone() }));
        }
        self.request_row_menu(Some(item));
    }

    fn request_row_menu(self: &Rc<Self>, expected: Option<ItemRef>) {
        self.enqueue(Input::ShowRowMenu {
            expected,
            input: self.input_revision.get(),
        });
    }

    fn current_menu_target(&self, item: &ItemRef, revision: u64) -> bool {
        self.accept_row_input.get()
            && self.revision.get() == revision
            && self.row_menu_target.borrow().as_ref() == Some(item)
    }

    pub(crate) fn show_row_menu(self: &Rc<Self>, item: &ItemRef) {
        let menus = self.row_menus.borrow();
        let Some(model) = menus.iter().find(|menu| menu.items.contains(item)) else {
            return;
        };
        let revision = self.revision.get();
        let group = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        let section = gio::Menu::new();
        let actions = self.row_actions.borrow();
        for item_action in &model.actions {
            let id = item_action.id;
            let Some(action) = actions.iter().find(|action| action.id == id) else {
                continue;
            };
            let name = format!("{id:?}").to_lowercase();
            let run = gio::SimpleAction::new(&name, None);
            let target = item.clone();
            let intent = action.intent.clone();
            run.connect_activate(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_, _| {
                    if picker.current_menu_target(&target, revision) {
                        if let Some(intent) = intent.as_deref() {
                            picker.enqueue(Input::Edit(intent.clone()));
                        } else {
                            picker.run_command(id);
                        }
                    }
                }
            ));
            group.add_action(&run);
            let entry = gio::MenuItem::new(Some(&item_action.label), Some(&format!("row.{name}")));
            if let Some(accel) = action.keys.first().and_then(keys::accelerator) {
                entry.set_attribute_value("accel", Some(&accel.to_variant()));
            }
            section.append_item(&entry);
        }
        menu.append_section(None, &section);
        for (index, commands) in model.groups.iter().enumerate() {
            let entries = gio::Menu::new();
            for (position, command) in commands.commands.iter().enumerate() {
                let name = format!("command-{index}-{position}");
                let run = gio::SimpleAction::new(&name, None);
                let (item, action) = (item.clone(), command.id);
                run.connect_activate(glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |_, _| {
                        if picker.current_menu_target(&item, revision) {
                            let intent = PickerIntent::RowAction {
                                item: item.clone(),
                                action,
                            };
                            if Presses::copies(action) {
                                picker.enqueue(Input::Press(picker.begin_press(), intent));
                            } else {
                                picker.enqueue(Input::Edit(intent));
                            }
                        }
                    }
                ));
                group.add_action(&run);
                entries.append(Some(&command.label), Some(&format!("row.{name}")));
            }
            if let Some(label) = &commands.label {
                menu.append_submenu(Some(label), &entries);
            } else {
                menu.append_section(None, &entries);
            }
        }
        drop(actions);
        drop(menus);
        self.popup_row_menu(item, &group, &menu);
    }

    fn popup_row_menu(self: &Rc<Self>, item: &ItemRef, group: &gio::SimpleActionGroup, menu: &gio::Menu) {
        let anchor = self
            .rows
            .borrow()
            .iter()
            .position(|row| &row.id == item)
            .and_then(|index| self.results.row_at_index(index as i32))
            .map(|row| row.upcast::<gtk::Widget>())
            .unwrap_or_else(|| self.details_button.clone().upcast());
        // Search holds the menu, pointing at the row: the results sit in a subtree that never takes
        // focus (search drives them), and a menu there could not take the keyboard either.
        self.search.insert_action_group("row", Some(group));
        let popover = gtk::PopoverMenu::from_model(Some(menu));
        popover.set_parent(&self.search);
        if let Some(bounds) = anchor.compute_bounds(&self.search) {
            popover.set_pointing_to(Some(&gdk::Rectangle::new(
                bounds.x() as i32,
                bounds.y() as i32,
                bounds.width() as i32,
                bounds.height() as i32,
            )));
        }
        popover.set_has_arrow(false);
        popover.set_position(gtk::PositionType::Top);
        popover.set_halign(gtk::Align::Start);
        popover.connect_closed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |popover| {
                // A menu item closes the menu before it runs its action, and the
                // actions live on its parent: unparent once the action has run.
                picker.row_menu_open.set(false);
                let popover = popover.clone();
                glib::idle_add_local_once(move || popover.unparent());
                picker.search.grab_focus_without_selecting();
            }
        ));
        self.cancel_speech();
        popover.popup();
        // Mutter can decline the grab when the opening key is already up.
        // An unmapped popover never gets a close event to release Search.
        if !popover.is_mapped() {
            popover.popdown();
            return;
        }
        self.row_menu_open.set(true);
        name_menu_items(popover.upcast_ref());
    }

    /// The save dialog asks before replacing a file. The engine then copies.
    fn save_file_copy(self: &Rc<Self>, item: ItemRef, name: String, attachment: Option<String>) {
        let dialog = gtk::FileDialog::builder().initial_name(name).build();
        let window = self.search.root().and_downcast::<gtk::Window>();
        let picker = Rc::downgrade(self);
        let outside = Outside::new(self);
        dialog.save(window.as_ref(), gio::Cancellable::NONE, move |chosen| {
            drop(outside);
            let destination = chosen.ok().and_then(crate::local_path);
            if let (Some(picker), Some(destination)) = (picker.upgrade(), destination) {
                let replace = std::path::Path::new(&destination).exists();
                let intent = match attachment {
                    Some(attachment) => PickerIntent::SaveAttachment {
                        item,
                        attachment,
                        destination,
                        replace,
                    },
                    None => PickerIntent::SavePdfCopy {
                        item,
                        destination,
                        replace,
                    },
                };
                picker.enqueue(Input::Edit(intent));
            }
        });
    }

    /// The one executor for what a reply asks: run a command, copy what a row command
    /// made, or open its PDF or Zotero item.
    pub(super) fn perform_effect(self: &Rc<Self>, effect: PickerEffect, press: Option<Press>) {
        let can_copy = || {
            press.is_some_and(|press| {
                self.owns_focus() && self.presses.current(press, Some(self.clipboard_changes.get()))
            })
        };
        let copying = matches!(effect, PickerEffect::CopyCitation { .. } | PickerEffect::Copy { .. });
        let done = match effect {
            PickerEffect::Run { action } => {
                self.run_effect_command(action);
                true
            }
            PickerEffect::ReopenLibrary {} => {
                // The opening decides whether the library and its query changed.
                // Replay any later typing only after that answer arrives.
                self.pending.borrow_mut().push_front(Input::ReopenLibrary);
                true
            }
            PickerEffect::CopyCitation { content } => {
                let data = citation_content(&content.text, content.html.as_deref(), content.rtf.as_deref());
                if !can_copy() {
                    return;
                }
                self.publish_copy(&data)
            }
            PickerEffect::Copy { text } => {
                if !can_copy() {
                    return;
                }
                self.publish_copy(&gdk::ContentProvider::for_value(&text.to_value()))
            }
            PickerEffect::Open { uri, page } => open_link(&uri, page),
            // The file manager selects the file, through the portal when sandboxed.
            PickerEffect::Reveal { uri } => {
                let status = self.status.clone();
                let window = self.search.root().and_downcast::<gtk::Window>();
                gtk::FileLauncher::new(Some(&gio::File::for_uri(&uri))).open_containing_folder(
                    window.as_ref(),
                    gio::Cancellable::NONE,
                    move |result| {
                        if result.is_err() {
                            status.set_text(&word("picker-native-request-failed"));
                            status.set_visible(true);
                        }
                    },
                );
                true
            }
            PickerEffect::Attachments {
                files,
                item,
                read,
                open,
                save,
            } => {
                let revision = self.revision.get();
                let menu = gio::Menu::new();
                let group = gio::SimpleActionGroup::new();
                for (index, file) in files.into_iter().enumerate() {
                    let actions = gio::Menu::new();
                    if file.can_read {
                        let name = format!("file-{index}-read");
                        let run = gio::SimpleAction::new(&name, None);
                        let target = item.clone();
                        let attachment = file.id.clone();
                        run.connect_activate(glib::clone!(
                            #[weak(rename_to = picker)]
                            self,
                            move |_, _| {
                                if picker.current_menu_target(&target, revision) {
                                    picker.enqueue(Input::Edit(PickerIntent::ReadAttachment {
                                        item: target.clone(),
                                        attachment: attachment.clone(),
                                        part: None,
                                    }));
                                }
                            }
                        ));
                        group.add_action(&run);
                        actions.append(Some(&read), Some(&format!("row.{name}")));
                    }
                    for (saving, label) in [(false, &open), (true, &save)] {
                        if !saving && !file.can_open {
                            continue;
                        }
                        let name = format!("file-{index}-{saving}");
                        let run = gio::SimpleAction::new(&name, None);
                        let target = item.clone();
                        let file = file.clone();
                        run.connect_activate(glib::clone!(
                            #[weak(rename_to = picker)]
                            self,
                            move |_, _| {
                                if !picker.current_menu_target(&target, revision) {
                                    return;
                                }
                                if saving {
                                    picker.save_file_copy(target.clone(), file.name.clone(), Some(file.id.clone()));
                                } else {
                                    picker.enqueue(Input::Edit(PickerIntent::OpenAttachment {
                                        item: target.clone(),
                                        attachment: file.id.clone(),
                                    }));
                                }
                            }
                        ));
                        group.add_action(&run);
                        actions.append(Some(label), Some(&format!("row.{name}")));
                    }
                    menu.append_submenu(Some(&file.label.replace('_', "__")), &actions);
                }
                self.popup_row_menu(&item, &group, &menu);
                true
            }
            PickerEffect::SaveCopy { item, name } => {
                self.save_file_copy(item, name, None);
                true
            }
            PickerEffect::Highlights { value } => {
                highlights_dialog(value).present(Some(&self.search));
                true
            }
            PickerEffect::Reading { value } => {
                self.show_reading(value);
                true
            }
            PickerEffect::QuickLook { uris } => quick_look::show(self.search.upcast_ref(), uris),
            PickerEffect::Preview { item, printed, words } => {
                self.open_preview(
                    &item,
                    preview_window::Location {
                        printed,
                        words,
                        ..Default::default()
                    },
                );
                true
            }
        };
        if done
            && copying
            && let Some(message) = self.copy_confirmation.borrow().as_ref()
        {
            self.set_status(message);
            self.search
                .announce(message, gtk::AccessibleAnnouncementPriority::Medium);
        }
        if !done {
            self.set_status(&word("picker-native-request-failed"));
        }
    }

    /// Show one part of an attachment's words, in the view already open when
    /// this answers a turn there.
    fn show_reading(self: &Rc<Self>, value: PickerReading) {
        let shown = self
            .search
            .root()
            .and_downcast::<adw::ApplicationWindow>()
            .and_then(|window| window.visible_dialog())
            .filter(|dialog| dialog.widget_name() == READING);
        if value.turned && shown.is_none() {
            return; // Closed while the part was being read.
        }
        let title = value.title.clone();
        let (view, text) = self.reading_view(value);
        if let Some(dialog) = shown {
            dialog.set_child(Some(&view));
        } else {
            let dialog = text_dialog(&title, &view);
            dialog.set_widget_name(READING);
            dialog.connect_closed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| picker.enqueue(Input::Edit(PickerIntent::CloseReading {}))
            ));
            dialog.present(Some(&self.search));
        }
        text.grab_focus();
    }

    fn reading_view(self: &Rc<Self>, value: PickerReading) -> (adw::ToolbarView, gtk::TextView) {
        let (text, heading, supporting) = plain_text(&value.reference);
        let buffer = text.buffer();
        let mut end = buffer.end_iter();
        buffer.insert_with_tags(&mut end, &value.reference, &[&heading]);
        for line in value.file.iter().chain([&value.note]) {
            buffer.insert(&mut end, "\n");
            buffer.insert_with_tags(&mut end, line, &[&supporting]);
        }
        if !value.text.is_empty() {
            buffer.insert(&mut end, "\n\n");
            buffer.insert(&mut end, &value.text);
        }
        buffer.place_cursor(&buffer.start_iter());
        let view = text_view(&text);
        if let Some(label) = &value.open {
            let button = gtk::Button::with_label(label);
            let (item, attachment) = (value.item.clone(), value.attachment.clone());
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |button| {
                    if let Some(dialog) = button
                        .ancestor(adw::Dialog::static_type())
                        .and_downcast::<adw::Dialog>()
                    {
                        dialog.close();
                    }
                    picker.enqueue(Input::Edit(PickerIntent::OpenAttachment {
                        item: item.clone(),
                        attachment: attachment.clone(),
                    }));
                }
            ));
            let bar = gtk::ActionBar::new();
            bar.pack_end(&button);
            view.add_bottom_bar(&bar);
        }
        if let Some(position) = &value.position {
            let bar = gtk::ActionBar::new();
            bar.set_center_widget(Some(&gtk::Label::new(Some(position))));
            let button = |turn: &PickerReadingTurn| {
                let button = gtk::Button::with_label(&turn.label);
                let (item, attachment, part) = (value.item.clone(), value.attachment.clone(), turn.part);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |_| {
                        picker.enqueue(Input::Edit(PickerIntent::ReadAttachment {
                            item: item.clone(),
                            attachment: attachment.clone(),
                            part: Some(part),
                        }));
                    }
                ));
                button
            };
            if let Some(turn) = &value.previous {
                bar.pack_start(&button(turn));
            }
            if let Some(turn) = &value.next {
                bar.pack_end(&button(turn));
            }
            view.add_bottom_bar(&bar);
        }
        (view, text)
    }

    /// A command the palette or Return asked for, run as its key would.
    pub(super) fn run_effect_command(self: &Rc<Self>, action: PickerActionId) {
        use PickerActionId::*;
        match action {
            CopyOnlineResult => self.copy_online_result(),
            Settings => {
                if let Some(app) = gio::Application::default() {
                    app.activate_action("settings", None);
                }
            }
            Page => self.pending.borrow_mut().push_front(Input::Command(Page)),
            Format | WhyFormat => {
                if self.format.button.is_sensitive() {
                    self.format.popup();
                    if action == WhyFormat {
                        self.pending.borrow_mut().push_front(Input::WhyFormat);
                    }
                }
            }
            Reload => self.pending.borrow_mut().push_front(Input::Reload),
            _ => self.run_command(action),
        }
    }

    /// Run one engine command chosen from Actions, as its key would.
    /// A menu that is open stays as it is until one of its commands changes.
    pub(super) fn show_citation_menu(self: &Rc<Self>, actions: &[PickerAction]) {
        let offered: Vec<_> = actions
            .iter()
            .filter(|action| action.citation_menu && action.enabled)
            .collect();
        let commands: Vec<_> = offered
            .iter()
            .map(|action| (action.id, action.label.clone(), action.checked))
            .collect();
        if *self.citation_commands.borrow() == commands {
            return;
        }
        self.citation_commands.replace(commands);
        self.citation_menu.remove_all();
        let group = gio::SimpleActionGroup::new();
        for action in &offered {
            let name = format!("{:?}", action.id).to_lowercase();
            let run = match action.checked {
                Some(on) => gio::SimpleAction::new_stateful(&name, None, &on.to_variant()),
                None => gio::SimpleAction::new(&name, None),
            };
            let id = action.id;
            run.connect_activate(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_, _| picker.run_command(id)
            ));
            group.add_action(&run);
            let entry = gio::MenuItem::new(Some(&action.label), Some(&format!("citation.{name}")));
            if let Some(accel) = action.keys.first().and_then(keys::accelerator) {
                entry.set_attribute_value("accel", Some(&accel.to_variant()));
            }
            self.citation_menu.append_item(&entry);
        }
        let order = offered.iter().find(|action| action.id == PickerActionId::KeepOrder);
        self.order_button.set_visible(order.is_some());
        self.order_status.set_visible(order.is_some());
        if let Some(action) = order {
            self.order_status.set_text(&word(if action.checked == Some(true) {
                "picker-order-kept"
            } else {
                "picker-order-style"
            }));
            self.order_button.set_label(&action.label);
        }
        self.order_button.insert_action_group("citation", Some(&group));
        self.citation_options.insert_action_group("citation", Some(&group));
        self.citation_options.set_visible(!offered.is_empty());
    }

    pub(super) fn run_command(self: &Rc<Self>, command: PickerActionId) {
        use PickerActionId::*;
        match command {
            CopyOnlineResult => self.enqueue(Input::CopyOnlineResult),
            Peek => self.toggle_peek(),
            // Opens or folds the citation, as clicking its shelf does.
            CitationDetails => {
                if self.details_button.is_visible() {
                    self.citation_clicked();
                }
            }
            // The same key folds the chooser away again, as its button does.
            Format => {
                if !self.format.dismiss() {
                    self.format.popup();
                }
            }
            WhyFormat | Settings => self.run_effect_command(command),
            Practice => self.enqueue(Input::StartPractice),
            ClearSearch => self.clear_search(),
            Library | ChooseLibrary => self.open_chooser(false),
            ChooseManuscript => self.choose_manuscript(),
            // Choosing the file again grants access through the document portal.
            AllowFileAccess => self.open_file_chooser(self.library_file.borrow().as_deref()),
            LocateLibrary => self.open_chooser(true),
            SuggestClipboard => self.clipboard_tool.emit_clicked(),
            SearchFromScreen => self.search_from_screen(),
            ReadPagePhoto => self.read_page_photo(),
            OpenSource => self.open_source(self.library_file.borrow().as_deref()),
            Reload => self.enqueue(Input::Reload),
            LargerText => self.step_text_size(1),
            SmallerText => self.step_text_size(-1),
            ResetTextSize => self.save_text_size(TextSize::Default),
            RowMenu => {
                // A keyboard request follows any queued navigation. Commands
                // must restore the same underlying reference before opening.
                let target = if self.palette.borrow().is_some() {
                    let target = self.row_menu_target.borrow().clone();
                    self.enqueue(Input::Edit(PickerIntent::ClosePalette));
                    target
                } else {
                    None
                };
                self.request_row_menu(target);
            }
            OpenIbisWindow => {
                let _ = self.search.activate_action("app.ibis-window", None);
            }
            CheckLibrary => {
                let _ = self.search.activate_action("app.check-library", None);
            }
            KeyboardHelp => {
                let _ = self.search.activate_action("app.shortcuts", None);
            }
            AllowPaste => {
                if let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
                    self.allow_paste(&window);
                }
            }
            ShareReferences => {
                self.share
                    .replace(self.entries.borrow().iter().map(|entry| entry.row.id.clone()).collect());
                let _ = self.search.activate_action("app.ibis-window", None);
            }
            DismissNotice => self.dismiss_notice(),
            // The notice's own answer, such as Restart to Update, only while that notice shows.
            RespondToNotice => {
                if self
                    .notice
                    .borrow()
                    .as_ref()
                    .is_some_and(|notice| notice.command == Some(RespondToNotice))
                {
                    self.answer_notice();
                }
            }
            ReviewAiAdditions => {
                let _ = self.search.activate_action("app.review-ai-additions", None);
            }
            CitedSinceOpening => {
                let _ = self.search.activate_action("app.cited-since-opening", None);
            }
            // With nothing typed, the Ibis window's Paste to Add; otherwise the typed text is looked up.
            AddReference => {
                let text = self.search.text().trim().to_owned();
                if text.is_empty() {
                    let _ = self.search.activate_action("app.add-reference", None);
                } else {
                    let sends = self.lookup_sends.borrow().clone();
                    self.enqueue(Input::Edit(PickerIntent::AddReference { text, sends }));
                }
            }
            Actions => self.toggle_commands(false),
            FocusFooter => {
                if !self.copy.is_mapped() || !self.copy.grab_focus() {
                    self.commands.grab_focus();
                }
            }
            ResetPosition => {
                // A fresh native surface asks the compositor to apply its initial
                // placement again. Keep the GTK tree, draft and delivery target.
                if let Some(window) = self.search.root().and_downcast::<gtk::Window>() {
                    window.set_visible(false);
                    gtk::prelude::WidgetExt::unrealize(&window);
                    window.present();
                    self.search.grab_focus_without_selecting();
                }
            }
            // The engine never offers desktop Word automation on Linux.
            WordBibliography | WordRefresh | WordRestyle => self.set_status(&word("settings-word-missing")),
            VerifyCitations | CheckCopiedCitation => {
                self.cancel_speech();
                verification::show(&self.search, self.file.borrow().clone(), command);
            }
            _ => {
                let actions = self.row_actions.borrow();
                let action = actions.iter().find(|action| action.id == command);
                let variant = action.and_then(|action| action.deliver);
                let lookup = action.and_then(pressed_lookup);
                drop(actions);
                match (variant, lookup) {
                    (Some(variant), _) => self.submit(None, variant),
                    (_, Some(lookup)) => self.enqueue(Input::Edit(lookup)),
                    _ => self.enqueue(Input::Command(command)),
                }
            }
        }
    }

    /// Search for the lines Tesseract reads from the selected screen area.
    fn search_from_screen(self: &Rc<Self>) {
        if self.reading_screen.replace(true) {
            return;
        }
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            self.reading_screen.set(false);
            return;
        };
        let Some(app) = window.application() else {
            self.reading_screen.set(false);
            return;
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            async move {
                let read = screen_text::read(&window, &app, catalogue::language().tag()).await;
                picker.reading_screen.set(false);
                window.present();
                picker.search.grab_focus_without_selecting();
                let problem = match read {
                    Ok(lines) => {
                        picker.enqueue(Input::Edit(PickerIntent::ScreenText { lines }));
                        return;
                    }
                    Err(screen_text::Failure::Cancelled) => return,
                    Err(screen_text::Failure::NoCapture) => "picker-native-screen-capture-unavailable",
                    Err(screen_text::Failure::NoReader) => "picker-native-screen-reader-missing",
                };
                picker.set_status(&word(problem));
            }
        ));
    }
}

/// Selectable, read-only plain text, with its tags for a heading and for supporting lines.
fn plain_text(label: &str) -> (gtk::TextView, gtk::TextTag, gtk::TextTag) {
    use glib::translate::IntoGlib;
    let text = gtk::TextView::builder()
        .editable(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(design::GAP_SECTION)
        .right_margin(design::GAP_SECTION)
        .top_margin(design::GAP_GROUP)
        .bottom_margin(design::GAP_SECTION)
        .build();
    text.update_property(&[gtk::accessible::Property::Label(label)]);
    let buffer = text.buffer();
    let heading = gtk::TextTag::builder().weight(pango::Weight::Bold.into_glib()).build();
    let supporting = gtk::TextTag::builder().style(pango::Style::Italic).build();
    buffer.tag_table().add(&heading);
    buffer.tag_table().add(&supporting);
    (text, heading, supporting)
}

fn text_view(text: &gtk::TextView) -> adw::ToolbarView {
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(text)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&scroll));
    view
}

fn text_dialog(title: &str, view: &adw::ToolbarView) -> adw::Dialog {
    adw::Dialog::builder()
        .title(title)
        .content_width(layout_tokens::PICKER_COMPACT_DESKTOP_WIDTH as i32)
        .content_height(layout_tokens::SETTINGS_HEIGHT as i32)
        .child(view)
        .build()
}

/// One selectable, read-only document. The reference, quotes and comments are plain text.
fn highlights_dialog(value: PickerHighlights) -> adw::Dialog {
    let (text, heading, supporting) = plain_text(&value.reference);
    let buffer = text.buffer();
    let mut end = buffer.end_iter();
    buffer.insert_with_tags(&mut end, &value.reference, &[&heading]);
    if let Some(message) = value.message {
        buffer.insert(&mut end, "\n\n");
        buffer.insert(&mut end, &message);
    }
    for mark in value.marks {
        buffer.insert(&mut end, "\n\n");
        if let Some(page) = mark.page {
            buffer.insert_with_tags(&mut end, &page, &[&supporting]);
            buffer.insert(&mut end, "\n");
        }
        buffer.insert(&mut end, &mark.quote);
        if let Some(comment) = mark.comment {
            buffer.insert(&mut end, "\n");
            buffer.insert_with_tags(&mut end, &comment, &[&supporting]);
        }
    }
    buffer.place_cursor(&buffer.start_iter());
    text_dialog(&value.title, &text_view(&text))
}
