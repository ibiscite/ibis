use super::*;

pub struct Welcome {
    window: adw::Window,
    pub library: LibraryRow,
    shortcut: adw::ActionRow,
    open: gtk::Button,
    paste: Option<Rc<PreferenceRow>>,
    paste_access: Option<PasteAccess>,
}

impl Welcome {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: &Declaration,
        select: impl Fn(LibraryChoice) + 'static,
        open_picker: impl Fn() + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
        allow_paste: impl Fn(&gtk::Window) + 'static,
    ) -> Self {
        let onboarding = &declaration.onboarding;
        let text = |id| declaration.words[id].as_str();
        let window = adw::Window::builder()
            .title(text(onboarding.title))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .default_width(560)
            .default_height(540)
            .build();
        window.set_application(parent.application().as_ref());

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(12)
            .margin_bottom(24)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&crate::icons::welcome_mark());
        let job = gtk::Label::builder()
            .label(text(onboarding.job))
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["title-2"])
            .build();
        content.append(&job);

        let group = adw::PreferencesGroup::new();
        let library = LibraryRow::new(&onboarding.library, &declaration.words, &window, select);
        group.add(&library.row);
        group.add(&library.problem);
        let shortcut = action_row(&onboarding.shortcut, &declaration.words);
        group.add(&shortcut);
        content.append(&group);
        content.append(&library.found);

        // GNOME's onboarding pattern: one pill button, centred under the setup it finishes.
        let open = gtk::Button::builder()
            .label(text(onboarding.open))
            .css_classes(["pill", "suggested-action"])
            .halign(gtk::Align::Center)
            .sensitive(false)
            .build();
        open.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| {
                window.close();
                open_picker();
            }
        ));

        // The rarer choices wait in a closed expander row, as Settings keeps More options.
        let optional = adw::ExpanderRow::builder()
            .title(text(onboarding.optional_title))
            .build();
        let mut paste = None;
        let mut paste_access = None;
        let select_preference: Rc<dyn Fn(Preference, PreferenceValue)> = Rc::new(select_preference);
        let allow_paste: Rc<dyn Fn(&gtk::Window)> = Rc::new(allow_paste);
        for item in &onboarding.optional {
            let row = &item.row;
            if matches!(row.binding, Binding::Preference { key: Preference::Paste }) {
                paste = PreferenceRow::new(row, &declaration.words, select_preference.clone());
                if let Some(paste) = &paste {
                    optional.add_row(&paste.row);
                }
            }
            if let Binding::Native {
                key: ibis_engine::settings::declaration::Native::PasteAccess,
            } = row.binding
            {
                let access = PasteAccess::new(row, &declaration.words, &window, allow_paste.clone());
                optional.add_row(&access.row);
                paste_access = Some(access);
            }
        }
        let more = adw::PreferencesGroup::new();
        more.add(&optional);
        more.set_visible(paste.is_some() || paste_access.is_some());
        content.append(&more);
        content.append(&open);
        let clamp = adw::Clamp::builder()
            .maximum_size(440)
            .valign(gtk::Align::Center)
            .child(&content)
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&clamp)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&scroller));
        window.set_content(Some(&toolbar));
        Self {
            window,
            library,
            shortcut,
            open,
            paste,
            paste_access,
        }
    }

    pub fn present(&self, shortcut: Option<&str>, status: Option<&str>) {
        self.set_shortcut(shortcut, status);
        self.window.present();
    }

    pub fn window(&self) -> &adw::Window {
        &self.window
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn waiting_for_shortcut(&self) -> bool {
        self.is_visible() && self.open.is_sensitive()
    }

    pub fn hide(&self) {
        self.window.set_visible(false);
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        show_shortcut(&self.shortcut, shortcut.or(status));
    }

    pub fn saved(&self, state: &SettingsResult) {
        self.library.saved(state);
        self.open.set_sensitive(!state.libraries.is_empty());
        if let Some(paste) = &self.paste {
            paste.confirm(&state.preferences.value(Preference::Paste));
        }
    }

    pub fn paste_access(&self, enabled: bool, ready: bool) {
        if let Some(access) = &self.paste_access {
            access.update(enabled, ready);
        }
    }

    pub fn unavailable(&self) {
        self.library.unavailable();
        self.open.set_sensitive(false);
    }
}
