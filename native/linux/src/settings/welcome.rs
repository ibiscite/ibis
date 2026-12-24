use super::*;
use crate::layout_tokens::{WELCOME_HEIGHT, WELCOME_WIDTH};
use ibis_core::contract::settings::WritingPlace;
use ibis_engine::settings::declaration::OnboardingStepId;

/// The guide stays optional, with navigation outside the scrolling content.
pub struct Welcome {
    window: adw::Window,
    pub library: LibraryRow,
    shortcut: adw::ActionRow,
    configure_shortcut: gtk::Button,
    key_format: adw::ActionRow,
    writing: adw::PreferencesGroup,
    places: Rc<RefCell<Vec<WritingPlace>>>,
    checks: Vec<(WritingPlace, gtk::CheckButton)>,
    preferences: Vec<Rc<PreferenceRow>>,
    pages: adw::Carousel,
    practice: gtk::Widget,
    result: gtk::Label,
    try_button: gtk::Button,
    try_open: String,
    try_again: String,
}

#[derive(Clone, Copy)]
pub enum WelcomeAction {
    Connect,
    Library,
    Practice,
    Finish,
}

impl Welcome {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: &Declaration,
        select: impl Fn(LibraryChoice) + 'static,
        action: impl Fn(WelcomeAction) + 'static,
        choose_places: impl Fn(Vec<WritingPlace>) + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
    ) -> Self {
        let onboarding = &declaration.onboarding;
        let words = &declaration.words;
        let text = |id: &str| words.get(id).cloned().unwrap_or_else(|| word(id));
        let window = adw::Window::builder()
            .title(text(onboarding.title))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .default_width(WELCOME_WIDTH as i32)
            .default_height(WELCOME_HEIGHT as i32)
            .build();
        window.set_application(parent.application().as_ref());
        crate::keys::close_on_escape(&window);

        let pages = adw::Carousel::builder().interactive(false).vexpand(true).build();
        let progress = adw::WindowTitle::new("", "");
        let back = gtk::Button::with_label(&text("onboarding-back"));
        let close = gtk::Button::with_label(&text("onboarding-card-close"));
        close.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| window.close()
        ));
        let skip = gtk::Button::with_label(&text(onboarding.skip_practice));
        let next = gtk::Button::builder().css_classes(["suggested-action"]).build();

        let library = LibraryRow::new(&onboarding.library, words, select);
        let shortcut = if Compositor::current() == Compositor::Hyprland {
            opening_shortcut(&onboarding.shortcut, words)
        } else {
            action_row(&onboarding.shortcut, words)
        };
        let configure_shortcut = gtk::Button::builder()
            .label(text("shortcuts-configure"))
            .valign(gtk::Align::Center)
            .action_name("app.welcome-shortcut")
            .action_target(&true.to_variant())
            .visible(Compositor::current() != Compositor::Hyprland)
            .build();
        if Compositor::current() != Compositor::Hyprland {
            shortcut.add_suffix(&configure_shortcut);
        }
        let key_format = adw::ActionRow::builder()
            .title(text("settings-default-key-format"))
            .use_markup(false)
            .subtitle(text("settings-format-default"))
            .build();
        let try_open = text(onboarding.try_open);
        let try_again = text(onboarding.try_done_button);
        let try_button = gtk::Button::with_label(&try_open);
        try_button.set_halign(gtk::Align::Start);
        let result = gtk::Label::builder().selectable(true).visible(false).build();
        let action: Rc<dyn Fn(WelcomeAction)> = Rc::new(action);
        try_button.connect_clicked({
            let action = Rc::clone(&action);
            move |_| action(WelcomeAction::Practice)
        });

        let writing_group = adw::PreferencesGroup::new();
        let places = Rc::new(RefCell::new(Vec::new()));
        let mut checks = Vec::new();
        let choose_places = Rc::new(choose_places);
        let mut preferences = Vec::new();
        let select_preference: Rc<dyn Fn(Preference, PreferenceValue)> = Rc::new(select_preference);
        let mut practice: Option<gtk::Widget> = None;
        for step in &onboarding.steps {
            let content = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(design::GAP_GROUP)
                .valign(gtk::Align::Center)
                .build();
            let teach = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
            let hero = match step.id {
                OnboardingStepId::Library => symbol("accessories-dictionary-symbolic"),
                OnboardingStepId::Practice => symbol("edit-paste-symbolic"),
                OnboardingStepId::Writing => symbol("document-edit-symbolic"),
            };
            match step.id {
                OnboardingStepId::Library => {
                    let group = adw::PreferencesGroup::new();
                    group.add(&library.welcome_file(&window, onboarding.file, words));
                    group.add(&library.problem);
                    for (id, destination) in [
                        ("settings-welcome-connect", WelcomeAction::Connect),
                        (onboarding.sample, WelcomeAction::Practice),
                        ("settings-welcome-library-button", WelcomeAction::Library),
                    ] {
                        let row = adw::ActionRow::builder().title(text(id)).activatable(true).build();
                        let action = Rc::clone(&action);
                        row.connect_activated(move |_| action(destination));
                        group.add(&row);
                    }
                    content.append(&group);
                    content.append(&library.found);
                }
                OnboardingStepId::Practice => {
                    let sentence = label(&text(onboarding.try_sentence));
                    sentence.add_css_class("title-4");
                    teach.append(&sentence);
                    result.set_wrap(true);
                    result.set_xalign(0.0);
                    result.add_css_class("title-4");
                    teach.append(&result);
                    content.append(&try_button);
                    let more = adw::ExpanderRow::builder().title(text("settings-more")).build();
                    for tip in &onboarding.moves {
                        let row = adw::ActionRow::builder()
                            .title(text(tip.title))
                            .subtitle(text(tip.line))
                            .use_markup(false)
                            .build();
                        if let Some(keys) = &tip.keys {
                            let keys = gtk::Label::new(Some(keys));
                            keys.add_css_class("ibis-keycap");
                            row.add_suffix(&keys);
                        }
                        more.add_row(&row);
                    }
                    let group = adw::PreferencesGroup::new();
                    group.add(&more);
                    content.append(&group);
                }
                OnboardingStepId::Writing => {
                    let group = &writing_group;
                    for place in &onboarding.writing {
                        let check = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
                        let row = adw::ActionRow::builder()
                            .title(text(place.title))
                            .activatable_widget(&check)
                            .use_markup(false)
                            .build();
                        if let Some(value) = place.example.clone().or_else(|| place.line.map(text)) {
                            row.set_subtitle(&value);
                        }
                        row.add_prefix(&check);
                        let id = place.id;
                        checks.push((id, check.clone()));
                        check.connect_toggled(glib::clone!(
                            #[weak]
                            writing_group,
                            #[strong]
                            places,
                            #[strong]
                            choose_places,
                            move |check| {
                                if !writing_group.is_sensitive() {
                                    return;
                                }
                                let mut proposed = places.borrow().clone();
                                proposed.retain(|place| *place != id);
                                if check.is_active() {
                                    proposed.push(id);
                                }
                                writing_group.set_sensitive(false);
                                choose_places(proposed);
                            }
                        ));
                        group.add(&row);
                    }
                    group.add(&key_format);
                    content.append(group);
                    teach.append(&dim(&text(onboarding.writing_footer)));

                    let integrations = adw::PreferencesGroup::builder()
                        .title(text(onboarding.integrations_title))
                        .build();
                    for row in &onboarding.integrations {
                        match (&row.control, &row.binding) {
                            (Control::Integration { app }, _) => {
                                integrations.add(&integration_row(*app, row, words, &window));
                            }
                            (Control::Action { button }, Binding::OpenLink { url }) => {
                                integrations.add(&link_row(row, words, url, button));
                            }
                            _ => {}
                        }
                    }
                    content.append(&integrations);

                    let group = adw::PreferencesGroup::new();
                    group.add(&shortcut);
                    for row in &onboarding.quick_settings {
                        if matches!(row.binding, Binding::Native { key: Native::LoginItem }) {
                            group.add(&login::row(row, words, &window, Rc::new(|_| {})));
                        } else if let Some(preference) = PreferenceRow::new(row, words, Rc::clone(&select_preference)) {
                            group.add(&preference.row);
                            preferences.push(preference);
                        }
                    }
                    content.append(&group);
                    content.append(&label(&text(onboarding.home)));
                }
            }

            let page = page(&hero, &text(step.title), &text(step.line), &teach, &content);
            pages.append(&page);
            if step.id == OnboardingStepId::Practice {
                practice = Some(page);
            }
        }

        back.connect_clicked(glib::clone!(
            #[weak]
            pages,
            move |_| {
                let index = pages.position().round() as u32;
                if index > 0 {
                    pages.scroll_to(&pages.nth_page(index - 1), false);
                }
            }
        ));
        let practice = practice.expect("OnboardingStepId::Practice");
        let writing = onboarding
            .steps
            .iter()
            .position(|step| step.id == OnboardingStepId::Writing)
            .expect("OnboardingStepId::Writing") as u32;
        skip.connect_clicked(glib::clone!(
            #[weak]
            pages,
            move |_| pages.scroll_to(&pages.nth_page(writing), false)
        ));
        next.connect_clicked(glib::clone!(
            #[weak]
            pages,
            #[strong]
            action,
            move |_| {
                let index = pages.position().round() as u32;
                if index + 1 == pages.n_pages() {
                    action(WelcomeAction::Finish);
                } else {
                    pages.scroll_to(&pages.nth_page(index + 1), false);
                }
            }
        ));
        let progress_text = text("onboarding-progress");
        let titles = onboarding.steps.iter().map(|step| text(step.title)).collect::<Vec<_>>();
        let labels = onboarding.steps.iter().map(|step| text(step.next)).collect::<Vec<_>>();
        let update = glib::clone!(
            #[weak]
            practice,
            #[weak]
            back,
            #[weak]
            skip,
            #[weak]
            next,
            #[weak]
            result,
            #[weak]
            progress,
            move |pages: &adw::Carousel, index: u32| {
                back.set_sensitive(index > 0);
                let pending = pages.nth_page(index) == practice && !result.is_visible();
                skip.set_visible(pending);
                next.set_sensitive(!pending);
                if let Some(label) = labels.get(index as usize) {
                    next.set_label(label);
                }
                progress.set_title(&titles[index as usize]);
                progress.set_subtitle(
                    &progress_text
                        .replace("{IBIS_VALUE}", &(index + 1).to_string())
                        .replace("{IBIS_COUNT}", &pages.n_pages().to_string()),
                );
            }
        );
        update(&pages, 0);
        result.connect_visible_notify(glib::clone!(
            #[weak]
            pages,
            #[strong]
            update,
            move |_| update(&pages, pages.position().round() as u32)
        ));
        pages.connect_page_changed(update);
        pages.connect_page_changed(glib::clone!(
            #[weak]
            practice,
            #[weak]
            parent,
            move |pages, index| {
                if pages.nth_page(index) == practice
                    && let Some(app) = parent.application()
                {
                    app.activate_action("welcome-shortcut", Some(&false.to_variant()));
                }
            }
        ));

        let header = adw::HeaderBar::builder()
            .title_widget(&progress)
            .show_end_title_buttons(false)
            .build();
        header.pack_end(&close);
        let bar = gtk::ActionBar::new();
        bar.pack_start(&back);
        bar.pack_end(&next);
        bar.pack_end(&skip);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&pages));
        toolbar.add_bottom_bar(&bar);
        window.set_content(Some(&toolbar));
        window.set_default_widget(Some(&next));
        gtk::prelude::GtkWindowExt::set_focus(&window, Some(&next));
        Self {
            window,
            library,
            shortcut,
            configure_shortcut,
            key_format,
            writing: writing_group,
            places,
            checks,
            preferences,
            pages,
            practice,
            result,
            try_button,
            try_open,
            try_again,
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
        self.is_visible() && self.pages.nth_page(self.pages.position().round() as u32) == self.practice
    }

    pub fn practice_opened(&self) {
        self.pages.scroll_to(&self.practice, false);
        self.result.set_visible(false);
        self.try_button.set_label(&self.try_open);
    }

    pub fn practice_landed(&self, citation: &str) -> bool {
        if !self.waiting_for_shortcut() {
            return false;
        }
        self.result.set_label(citation);
        self.result.set_visible(true);
        self.try_button.set_label(&self.try_again);
        self.window.present();
        true
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        show_shortcut(&self.shortcut, shortcut.or(status));
        self.configure_shortcut
            .set_visible(shortcut.is_none() && Compositor::current() != Compositor::Hyprland);
    }

    pub fn saved(&self, state: &SettingsResult) {
        self.library.saved(state);
        let format = state
            .default_key_format
            .as_deref()
            .and_then(ibis_engine::outputs::find)
            .map_or_else(|| word("settings-format-default"), |format| format.name.clone());
        self.key_format.set_subtitle(&format);
        for preference in &self.preferences {
            preference.confirm(&state.preferences.value(preference.key));
        }
    }

    pub fn writing_finished(&self, saved: Option<Vec<WritingPlace>>) {
        if let Some(places) = saved {
            self.places.replace(places);
        } else {
            for (id, check) in &self.checks {
                check.set_active(self.places.borrow().contains(id));
            }
            self.key_format.set_subtitle(&word("settings-choice-failed"));
        }
        self.writing.set_sensitive(true);
    }

    pub fn rejected_preference(&self) {
        for preference in &self.preferences {
            preference.reject();
        }
    }

    pub fn unavailable(&self) {
        if !self.writing.is_sensitive() {
            self.writing_finished(None);
        }
        self.library.unavailable();
    }
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).wrap(true).xalign(0.0).build()
}

fn page(hero: &gtk::Widget, title: &str, line: &str, teach: &gtk::Box, content: &gtk::Box) -> gtk::Widget {
    let left = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .valign(gtk::Align::Center)
        .hexpand(true)
        .build();
    hero.set_halign(gtk::Align::Start);
    hero.set_margin_bottom(design::GAP_RELATED);
    left.append(hero);
    left.append(
        &gtk::Label::builder()
            .label(title)
            .wrap(true)
            .xalign(0.0)
            .css_classes(["title-1"])
            .accessible_role(gtk::AccessibleRole::Heading)
            .build(),
    );
    let line = dim(line);
    line.add_css_class("body");
    left.append(&line);
    teach.set_margin_top(design::GAP_RELATED);
    left.append(teach);
    content.set_hexpand(true);
    let columns = adw::WrapBox::builder()
        .wrap_policy(adw::WrapPolicy::Minimum)
        .child_spacing(design::GAP_PAGE)
        .line_spacing(design::GAP_SECTION)
        .valign(gtk::Align::Center)
        .margin_top(design::GAP_GROUP)
        .margin_bottom(design::GAP_GROUP)
        .margin_start(design::GAP_PAGE + design::GAP_GROUP)
        .margin_end(design::GAP_PAGE + design::GAP_GROUP)
        .build();
    columns.append(&left);
    columns.append(content);
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .child(&columns)
        .build()
        .upcast()
}

fn dim(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .max_width_chars(36)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build()
}

fn symbol(name: &str) -> gtk::Widget {
    gtk::Image::builder()
        .icon_name(name)
        .pixel_size(48)
        .css_classes(["accent"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
        .upcast()
}
