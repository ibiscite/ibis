//! Settings and Welcome, as opened from the picker, and what a changed setting does here.

use super::*;

impl Picker {
    pub(super) fn show_settings(self: &Rc<Self>, window: &adw::ApplicationWindow, shortcut: Option<&str>) {
        self.hide();
        let shortcut_registered = shortcut.is_some();
        let view = self.settings.get_or_init(|| {
            let view = settings::Settings::new(
                window,
                self.settings_declaration().clone(),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |choice| picker.choose_library_source(choice)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |key, value| picker.set_preference(key, value)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |command, binding| picker
                        .enqueue(Input::Ask(Turn::ChangeSettings(Change::SetKey { command, binding })))
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |act| picker.enqueue(match act {
                        settings::SettingsAct::ChooseLibrary => return picker.open_chooser(false),
                        settings::SettingsAct::OpenFile => Input::Ask(Turn::OpenSettingsFile),
                        settings::SettingsAct::Reset => Input::Ask(Turn::ChangeSettings(Change::ResetAll {})),
                        settings::SettingsAct::ClearHistory =>
                            Input::Ask(Turn::ChangeSettings(Change::ClearHistory {})),
                        settings::SettingsAct::SetEditorEndpoint(on) =>
                            Input::Ask(Turn::ChangeSettings(Change::SetEditorEndpoint { on })),
                        settings::SettingsAct::SetUnpaywallEmail(email) =>
                            Input::Ask(Turn::ChangeSettings(Change::SetUnpaywallEmail { email })),
                        settings::SettingsAct::Read => Input::Ask(Turn::ReadSettings),
                        settings::SettingsAct::ReloadLibrary => Input::Reload,
                        settings::SettingsAct::Diagnostics => Input::Diagnostics(shortcut_registered),
                    })
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |window| picker.allow_paste(window)
                ),
            );
            view.connect_hidden(glib::clone!(
                #[weak]
                window,
                #[weak(rename_to = picker)]
                self,
                move || {
                    if !picker.closed.get() && window.is_visible() {
                        if picker.choose_library.is_visible() && picker.choose_library.is_sensitive() {
                            gtk::prelude::GtkWindowExt::set_focus(&window, Some(&picker.choose_library));
                        } else if picker.search.is_sensitive() {
                            gtk::prelude::GtkWindowExt::set_focus(&window, Some(&picker.search));
                        }
                    }
                }
            ));
            view
        });
        view.present(shortcut);
        self.leave_practice();
        self.enqueue(Input::Ask(Turn::Discover));
        if self.process.borrow().is_none() {
            self.start(false);
        }
    }

    pub(super) fn settings_declaration(&self) -> &Rc<Declaration> {
        self.declaration.get_or_init(|| {
            Rc::new(
                declaration::compile(Platform::Linux, catalogue::language()).unwrap_or_else(|error| panic!("{error}")),
            )
        })
    }

    pub(super) fn show_welcome(
        self: &Rc<Self>,
        window: &adw::ApplicationWindow,
        shortcut: Option<&str>,
        status: Option<&str>,
    ) -> &settings::Welcome {
        self.step_aside(window);
        let view = self.welcome.get_or_init(|| {
            settings::Welcome::new(
                window,
                self.settings_declaration(),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |choice| picker.choose_library_source(choice)
                ),
                glib::clone!(
                    #[weak]
                    window,
                    #[weak(rename_to = picker)]
                    self,
                    move |action| {
                        use settings::WelcomeAction::*;
                        if matches!(action, Practice) {
                            window.present();
                            picker.enqueue(Input::WelcomePractice);
                            return;
                        }
                        if let Some(view) = picker.welcome.get() {
                            view.window().close();
                        }
                        picker.leave_practice();
                    }
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |places| picker
                        .enqueue(Input::Ask(Turn::ChangeSettings(Change::ChooseWritingPlaces { places })))
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |key, value| picker.set_preference(key, value)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |on, login| picker
                        .enqueue(Input::Ask(Turn::ChangeSettings(Change::UseRecommended { on, login })))
                ),
            )
        });
        view.present(shortcut, status);
        self.leave_practice();
        // Discovery also finds the libraries already on this computer.
        self.enqueue(Input::Ask(Turn::Discover));
        if self.process.borrow().is_none() {
            self.start(false);
        }
        view
    }

    /// Another computer's settings wait in the backup folder: say so once, from the desktop, and let
    /// the notification open Settings, where they wait for review. Nothing changes until the person chooses.
    fn tell_newer_settings(&self, state: &SettingsResult) {
        let Some(offer) = state.backup_folder.as_ref().and_then(|folder| folder.offer.as_ref()) else {
            return;
        };
        if self
            .told_newer_settings
            .replace(Some(offer.copy_fingerprint.clone()))
            .as_ref()
            == Some(&offer.copy_fingerprint)
        {
            return;
        }
        if let Some(app) = gio::Application::default() {
            let notification = gio::Notification::new(&offer.text);
            notification.set_body(Some(&word("settings-backup-review-body")));
            notification.set_default_action("app.settings");
            app.send_notification(Some("ibis-newer-settings"), &notification);
        }
    }

    /// Offers Undo once in Settings. The picker has the engine's own notice for its library.
    fn offer_undo(self: &Rc<Self>, undo: Option<&ibis_core::contract::settings::SettingsUndo>) {
        let Some(settings) = self.settings.get().filter(|view| view.is_visible()) else {
            return;
        };
        let Some(undo) = undo.filter(|undo| self.undo_offered.replace(undo.token) != undo.token) else {
            return;
        };
        let toast = adw::Toast::builder()
            .title(undo.text.as_str())
            .button_label(undo.label.as_str())
            .timeout(undo.seconds)
            .build();
        let token = undo.token;
        toast.connect_button_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Ask(Turn::UndoReset(token)))
        ));
        let toasts = settings.toasts();
        toasts.dismiss_all();
        toasts.add_toast(toast);
    }

    pub(super) fn settings_saved(self: &Rc<Self>, state: &SettingsResult) {
        self.delivery.configured(state);
        self.copy_confirmation.replace(state.copy_confirmation.clone());
        tray::settings(state);
        let saved = &state.preferences;
        let resize = self.picker_size.get() != saved.picker_size && self.screen_size.get().is_some();
        self.apply_picker_preferences(saved.picker_size, saved.search_icon, saved.double_click_sends);
        self.apply_look(saved.appearance, saved.accent, saved.density, saved.text_size);
        self.show_item_type.set(saved.show_item_type);
        if let Some(view) = self.settings.get() {
            view.saved(state);
        }
        if let Some(view) = self.welcome.get() {
            view.saved(state);
        }
        self.offer_undo(state.reset_undo.as_ref());
        self.tell_newer_settings(state);
        if let Some(sheet) = &state.library_sources
            && self.offering_sources.replace(false)
        {
            self.offer_sources(sheet);
        }
        self.update_paste_access();
        if state.preferences.paste && self.delivery.wanted.replace(false) {
            let window = gio::Application::default()
                .and_downcast::<gtk::Application>()
                .and_then(|app| app.active_window());
            self.request_paste(window.as_ref().filter(|window| window.is_mapped()));
        } else if state.preferences.paste && self.delivery.saved_grant() {
            // After a restart or a login, a grant saved earlier comes back
            // without a dialog, so the first summon pastes.
            self.request_paste(None);
        }
        if resize {
            self.enqueue(Input::Edit(PickerIntent::RefreshNotice {}));
        }
    }

    pub(super) fn set_preference(self: &Rc<Self>, key: Preference, value: PreferenceValue) {
        if key == Preference::Paste {
            self.delivery.wanted.set(value == PreferenceValue::Switch(true));
            if value == PreferenceValue::Switch(false) {
                self.delivery.stop_paste();
            }
        }
        self.enqueue(Input::Ask(Turn::ChangeSettings(Change::Set { key, value })));
    }

    pub(super) fn allow_paste(self: &Rc<Self>, window: &gtk::Window) {
        self.request_paste(Some(window));
    }

    pub(super) fn request_paste(self: &Rc<Self>, window: Option<&gtk::Window>) {
        self.delivery.ask(
            window,
            glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |keyboard| {
                    picker.delivery.finish_request(keyboard);
                    picker.update_paste_access();
                }
            ),
        );
    }

    pub(super) fn update_paste_access(&self) {
        let enabled = self.delivery.enabled.get();
        let ready = self.delivery.ready();
        tray::set_granted(self.delivery.available());
        if let Some(settings) = self.settings.get() {
            settings.paste_access(enabled, ready);
        }
    }

    pub(super) fn paste_ready(&self) -> bool {
        self.delivery.available() && self.delivery.focus.captured()
    }
}
