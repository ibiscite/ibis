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
                    move |row, binding| picker.native(Turn::ChangeSettings(Change::SetKey { row, binding }))
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |act| picker.native(match act {
                        settings::SettingsAct::ChooseLibrary => return picker.open_chooser(false),
                        settings::SettingsAct::OpenFile => Turn::OpenSettingsFile,
                        settings::SettingsAct::Reset => Turn::ChangeSettings(Change::ResetAll {}),
                        settings::SettingsAct::ClearHistory => Turn::ChangeSettings(Change::ClearHistory {}),
                        settings::SettingsAct::SetEditorEndpoint(on) =>
                            Turn::ChangeSettings(Change::SetEditorEndpoint { on }),
                        settings::SettingsAct::SetUnpaywallEmail(email) =>
                            Turn::ChangeSettings(Change::SetUnpaywallEmail { email }),
                        settings::SettingsAct::Read => Turn::ReadSettings,
                        settings::SettingsAct::ReloadLibrary => return picker.open(false, true),
                        settings::SettingsAct::Diagnostics =>
                            Turn::Diagnostics(connection::shell_facts(shortcut_registered)),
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
                    if !picker.closed.get() && window.is_visible() && picker.search.is_sensitive() {
                        gtk::prelude::GtkWindowExt::set_focus(&window, Some(&picker.search));
                    }
                }
            ));
            view
        });
        view.present(shortcut);
        self.native(Turn::Discover);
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
            let view = settings::Welcome::new(
                window,
                Rc::clone(self.settings_declaration()),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |choice| picker.choose_library_source(choice)
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move || {
                        if let Some(view) = picker.welcome.get() {
                            view.cancel_practice();
                        }
                    }
                ),
                glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |change| picker.native(Turn::ChangeSettings(change))
                ),
                Rc::new(glib::clone!(
                    #[weak(rename_to = picker)]
                    self,
                    move |window| picker.allow_paste(window)
                )),
            );
            view
        });
        view.present(shortcut, status);
        // Discovery also finds the libraries already on this computer.
        self.native(Turn::Discover);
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
            move |_| picker.native(Turn::UndoReset(token))
        ));
        let toasts = settings.toasts();
        toasts.dismiss_all();
        toasts.add_toast(toast);
    }

    pub(super) fn settings_saved(self: &Rc<Self>, state: &SettingsResult) {
        let was_enabled = self.delivery.enabled.get();
        self.delivery.configured(state);
        if was_enabled != self.delivery.enabled.get() {
            self.paste_changed();
        }
        tray::settings(state);
        crate::keys::set_home(&state.home_shortcuts);
        crate::preview_window::forget_keys();
        let saved = &state.preferences;
        self.placement.preference.set(Some(saved.picker_placement));
        self.apply_picker_preferences(saved.picker_size, saved.search_icon);
        self.apply_look(saved.appearance, saved.accent, saved.density, saved.text_size);
        self.item_icons(saved.show_item_type);
        self.can_suggest_manuscript.set(state.can_suggest_manuscript);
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
    }

    pub(super) fn set_preference(self: &Rc<Self>, key: Preference, value: PreferenceValue) {
        if key == Preference::Paste {
            self.delivery.wanted.set(value == PreferenceValue::Switch(true));
            if value == PreferenceValue::Switch(false) {
                self.delivery.stop_paste();
            }
        }
        self.native(Turn::ChangeSettings(Change::Set { key, value }));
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
                move |keyboard| picker.finish_paste_request(keyboard)
            ),
        );
    }

    pub(super) fn finish_paste_request(&self, keyboard: Option<Rc<crate::portal::Keyboard>>) {
        let was_ready = self.paste_ready();
        self.delivery.finish_request(keyboard);
        self.update_paste_access();
        if was_ready != self.paste_ready() {
            self.paste_changed();
        }
    }

    // Opening already supplied the original target. Only report a change
    // for that same target, never a switch to another window.
    fn paste_changed(&self) {
        if self.editor.borrow().is_none()
            && let Some(at) = self.drawn()
            && self.opening.get() == Some(at.opening)
        {
            self.press(
                at,
                PickerTouch::Front {
                    paste_ready: self.paste_ready(),
                    copy: None,
                },
            );
        }
    }

    pub(super) fn update_paste_access(&self) {
        let enabled = self.delivery.enabled.get();
        let ready = self.delivery.ready();
        tray::set_granted(self.delivery.available());
        if let Some(settings) = self.settings.get() {
            settings.paste_access(enabled, ready);
        }
        if let Some(view) = self.welcome.get() {
            view.paste_access(enabled, ready);
        }
    }

    pub(super) fn paste_ready(&self) -> bool {
        crate::demo_window::current().is_some() || self.delivery.available() && self.delivery.focus.captured()
    }
}
