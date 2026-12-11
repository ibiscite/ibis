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
            .default_width(520)
            .default_height(400)
            .build();
        window.set_application(parent.application().as_ref());

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(24)
            .margin_bottom(24)
            .margin_start(24)
            .margin_end(24)
            .build();
        content.append(&crate::icons::welcome_mark());
        let job = gtk::Label::builder()
            .label(text(onboarding.job))
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["title-4"])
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

        let open = gtk::Button::builder()
            .label(text(onboarding.open))
            .css_classes(["suggested-action"])
            .halign(gtk::Align::End)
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
        content.append(&open);

        let optional = gtk::Expander::new(Some(text(onboarding.optional_title)));
        let more = adw::PreferencesGroup::new();
        let mut paste = None;
        let mut paste_access = None;
        let select_preference: Rc<dyn Fn(Preference, PreferenceValue)> = Rc::new(select_preference);
        let allow_paste: Rc<dyn Fn(&gtk::Window)> = Rc::new(allow_paste);
        for item in &onboarding.optional {
            let row = &item.row;
            if matches!(row.binding, Binding::Preference { key: Preference::Paste }) {
                paste = PreferenceRow::new(row, &declaration.words, select_preference.clone());
                if let Some(paste) = &paste {
                    more.add(&paste.row);
                }
            }
            if let Binding::Native {
                key: ibis_engine::settings::declaration::Native::PasteAccess,
            } = row.binding
            {
                let access = PasteAccess::new(row, &declaration.words, &window, allow_paste.clone());
                more.add(&access.row);
                paste_access = Some(access);
            }
        }
        optional.set_child(Some(&more));
        content.append(&optional);
        let scroller = gtk::ScrolledWindow::builder().child(&content).build();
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
