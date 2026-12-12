use super::*;
use ibis_core::contract::settings::{WritingPlace, ZoteroPresence};
use ibis_engine::settings::declaration::OnboardingStepId;

/// Welcome: the engine's five pages, as GNOME Tour lays out a first run. A
/// carousel of pages with dots below, a flat Back and a suggested Continue.
/// Hello, choose a library, try one citation in the real picker over sample
/// papers, where you write, then the keys worth knowing. Closing at any page
/// leaves a working Ibis.
pub struct Welcome {
    window: adw::Window,
    pub library: LibraryRow,
    shortcut: adw::ActionRow,
    paste: Option<Rc<PreferenceRow>>,
    paste_access: Option<PasteAccess>,
    online: Option<Rc<PreferenceRow>>,
    pages: Rc<Pages>,
}

/// What the pages and their navigation share.
struct Pages {
    carousel: adw::Carousel,
    ids: Vec<OnboardingStepId>,
    back: gtk::Button,
    next: gtk::Button,
    found: gtk::Box,
    prompt: gtk::Label,
    landed: gtk::Label,
    try_button: gtk::Button,
    keys: RefCell<Option<String>>,
    landed_text: RefCell<Option<String>>,
    places: RefCell<Vec<WritingPlace>>,
    words: BTreeMap<&'static str, String>,
    prompt_keys: &'static str,
    prompt_button: &'static str,
    done: &'static str,
    done_open: &'static str,
    try_open: &'static str,
    try_again: &'static str,
    skip: &'static str,
    finish: &'static str,
}

impl Pages {
    fn index(&self) -> usize {
        self.carousel.position().round().max(0.0) as usize
    }

    fn step(&self) -> OnboardingStepId {
        self.ids.get(self.index()).copied().unwrap_or(OnboardingStepId::Hello)
    }

    fn go(&self, index: usize) {
        if let Some(page) = (index < self.carousel.n_pages() as usize).then(|| self.carousel.nth_page(index as u32)) {
            self.carousel.scroll_to(&page, true);
        }
    }

    /// Continue's words: Try it reads Skip until the citation lands; the last page finishes.
    fn update(&self) {
        let index = self.index();
        let last = index + 1 == self.ids.len();
        self.back.set_visible(index > 0);
        let landed = self.landed_text.borrow().is_some();
        let label = match self.step() {
            _ if last => self.finish,
            OnboardingStepId::Hello => "settings-welcome-get-started",
            OnboardingStepId::Practice if !landed => self.skip,
            _ => "onboarding-next",
        };
        self.next.set_label(&self.text(label));
        // Without a library Ibis still works: Try it uses sample papers, and the picker offers a library after.
        self.next.set_sensitive(true);
        let keys = self.keys.borrow();
        let prompt = match (landed, keys.as_deref()) {
            (true, Some(keys)) => self.text(self.done).replace("{IBIS_VALUE}", keys),
            (true, None) => self.text(self.done_open),
            (false, Some(keys)) => self.text(self.prompt_keys).replace("{IBIS_VALUE}", keys),
            (false, None) => self.text(self.prompt_button),
        };
        self.prompt.set_label(&prompt);
        self.landed.set_label(self.landed_text.borrow().as_deref().unwrap_or_default());
        self.landed.set_visible(landed);
        self.try_button
            .set_label(&self.text(if landed { self.try_again } else { self.try_open }));
    }

    fn text(&self, id: &str) -> String {
        self.words.get(id).cloned().unwrap_or_else(|| word(id))
    }
}

impl Welcome {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: &Declaration,
        select: impl Fn(LibraryChoice) + 'static,
        try_practice: impl Fn() + 'static,
        choose_places: impl Fn(Vec<WritingPlace>) + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
        allow_paste: impl Fn(&gtk::Window) + 'static,
    ) -> Self {
        let onboarding = &declaration.onboarding;
        let words = &declaration.words;
        let text = |id: &str| words.get(id).cloned().unwrap_or_else(|| word(id));
        let window = adw::Window::builder()
            .title(text(onboarding.title))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .default_width(600)
            .default_height(620)
            .build();
        window.set_application(parent.application().as_ref());

        let carousel = adw::Carousel::builder()
            .interactive(false)
            .allow_long_swipes(false)
            .vexpand(true)
            .build();
        let back = gtk::Button::builder()
            .label(text("onboarding-back"))
            .visible(false)
            .build();
        let next = gtk::Button::builder().css_classes(["suggested-action"]).build();
        let found = gtk::Box::builder()
            .spacing(6)
            .halign(gtk::Align::Center)
            .visible(false)
            .build();
        found.append(
            &gtk::Image::builder()
                .icon_name("emblem-ok-symbolic")
                .css_classes(["success"])
                .accessible_role(gtk::AccessibleRole::Presentation)
                .build(),
        );
        found.append(&gtk::Label::new(Some(&text(onboarding.hello_found))));
        let prompt = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["title-4"])
            .build();
        let landed = gtk::Label::builder()
            .css_classes(["accent", "heading"])
            .visible(false)
            .build();
        let try_button = gtk::Button::builder()
            .valign(gtk::Align::Center)
            .css_classes(["pill"])
            .build();
        let pages = Rc::new(Pages {
            carousel: carousel.clone(),
            ids: onboarding.steps.iter().map(|step| step.id).collect(),
            back: back.clone(),
            next: next.clone(),
            found: found.clone(),
            prompt: prompt.clone(),
            landed: landed.clone(),
            try_button: try_button.clone(),
            keys: RefCell::default(),
            landed_text: RefCell::default(),
            places: RefCell::default(),
            words: words.clone(),
            prompt_keys: onboarding.try_prompt,
            prompt_button: onboarding.try_prompt_button,
            done: onboarding.try_done,
            done_open: onboarding.try_done_open,
            try_open: onboarding.try_open,
            try_again: onboarding.try_done_button,
            skip: onboarding.skip,
            finish: onboarding.finish,
        });

        let select: Rc<dyn Fn(LibraryChoice)> = Rc::new(select);
        let library = LibraryRow::new(&onboarding.library, words, &window, {
            let select = Rc::clone(&select);
            move |choice| select(choice)
        });
        // zotero.org without the Zotero app: its Settings page takes the key.
        let zotero_web = adw::ActionRow::builder()
            .title(text(onboarding.zotero_web))
            .subtitle(text(onboarding.zotero_web_line))
            .activatable(true)
            .build();
        zotero_web.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        zotero_web.connect_activated(move |_| select(LibraryChoice::ZoteroWeb));
        let shortcut = action_row(&onboarding.shortcut, words);
        // Open at Login is on, as recommended, and takes effect when Welcome finishes.
        let login = adw::SwitchRow::builder()
            .title(text(onboarding.login))
            .subtitle(text(onboarding.login_line))
            .active(true)
            .build();
        let mut paste = None;
        let mut paste_access = None;
        let mut online = None;
        let try_practice: Rc<dyn Fn()> = Rc::new(try_practice);
        let select_preference: Rc<dyn Fn(Preference, PreferenceValue)> = Rc::new(select_preference);
        let allow_paste: Rc<dyn Fn(&gtk::Window)> = Rc::new(allow_paste);
        let choose_places: Rc<dyn Fn(Vec<WritingPlace>)> = Rc::new(choose_places);
        for step in &onboarding.steps {
            let title = text(step.title);
            let line = text(step.line);
            let content = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(18)
                .build();
            let hero: gtk::Widget = match step.id {
                OnboardingStepId::Hello => {
                    content.append(&found);
                    content.append(&dim(&text(onboarding.hello_note)));
                    crate::icons::mark_image(96).upcast()
                }
                OnboardingStepId::Library => {
                    let group = adw::PreferencesGroup::new();
                    group.add(&library.row);
                    group.add(&zotero_web);
                    group.add(&library.problem);
                    content.append(&group);
                    content.append(&library.found);
                    symbol("accessories-dictionary-symbolic")
                }
                OnboardingStepId::Practice => {
                    content.append(&prompt);
                    let group = adw::PreferencesGroup::new();
                    group.add(&shortcut);
                    let sample = adw::ActionRow::builder()
                        .title(text(onboarding.sample))
                        .subtitle(text("settings-welcome-sample-line"))
                        .activatable_widget(&try_button)
                        .build();
                    sample.add_suffix(&try_button);
                    group.add(&sample);
                    content.append(&group);
                    try_button.connect_clicked(glib::clone!(
                        #[strong]
                        try_practice,
                        #[weak]
                        pages,
                        move |_| {
                            pages.landed_text.replace(None);
                            pages.update();
                            try_practice();
                        }
                    ));
                    sentence(&text(onboarding.try_sentence), &landed).upcast()
                }
                OnboardingStepId::Writing => {
                    let group = adw::PreferencesGroup::new();
                    for place in &onboarding.writing {
                        let check = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
                        let row = adw::ActionRow::builder()
                            .title(text(place.title))
                            .activatable_widget(&check)
                            .build();
                        if let Some(value) = place.example.clone().or_else(|| place.line.map(text)) {
                            row.set_subtitle(&value);
                        }
                        row.add_prefix(&check);
                        let id = place.id;
                        check.connect_toggled(glib::clone!(
                            #[weak]
                            pages,
                            move |check| {
                                let mut places = pages.places.borrow_mut();
                                places.retain(|chosen| *chosen != id);
                                if check.is_active() {
                                    places.push(id);
                                }
                            }
                        ));
                        group.add(&row);
                    }
                    content.append(&group);
                    content.append(&dim(&text(onboarding.writing_footer)));
                    symbol("document-edit-symbolic")
                }
                OnboardingStepId::Tour => {
                    content.append(&tour(onboarding, words));
                    // Pasting at the cursor and its permission, as before; GNOME asks once, here or at the first paste.
                    let group = adw::PreferencesGroup::builder()
                        .description(text(onboarding.home))
                        .build();
                    for item in &onboarding.optional {
                        let row = &item.row;
                        if matches!(row.binding, Binding::Preference { key: Preference::Paste }) {
                            paste = PreferenceRow::new(row, words, select_preference.clone());
                            if let Some(paste) = &paste {
                                group.add(&paste.row);
                            }
                        }
                        if let Binding::Native {
                            key: ibis_engine::settings::declaration::Native::PasteAccess,
                        } = row.binding
                        {
                            let access = PasteAccess::new(row, words, &window, allow_paste.clone());
                            group.add(&access.row);
                            paste_access = Some(access);
                        }
                    }
                    group.add(&login);
                    // Basic lookups are on from the first run; this says what they send.
                    online = PreferenceRow::new(&onboarding.online, words, select_preference.clone());
                    if let Some(online) = &online {
                        group.add(&online.row);
                    }
                    content.append(&group);
                    symbol("input-keyboard-symbolic")
                }
            };
            carousel.append(&page(&hero, &title, &line, &content));
        }

        back.connect_clicked(glib::clone!(
            #[weak]
            pages,
            move |_| pages.go(pages.index().saturating_sub(1))
        ));
        next.connect_clicked(glib::clone!(
            #[weak]
            pages,
            #[weak]
            window,
            #[strong]
            choose_places,
            #[weak]
            login,
            move |_| {
                let index = pages.index();
                if index + 1 >= pages.ids.len() {
                    if login.is_active() {
                        start_at_login(&window, login.subtitle().map(String::from).unwrap_or_default());
                    }
                    window.close();
                    return;
                }
                // Leaving the places page forward saves what they chose.
                if pages.step() == OnboardingStepId::Writing {
                    choose_places(pages.places.borrow().clone());
                }
                pages.go(index + 1);
            }
        ));
        carousel.connect_page_changed(glib::clone!(
            #[weak]
            pages,
            move |_, _| pages.update()
        ));
        pages.update();

        let dots = adw::CarouselIndicatorDots::builder().carousel(&carousel).build();
        let bar = gtk::CenterBox::builder()
            .start_widget(&back)
            .center_widget(&dots)
            .end_widget(&next)
            .margin_top(12)
            .margin_bottom(18)
            .margin_start(18)
            .margin_end(18)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        toolbar.set_content(Some(&carousel));
        toolbar.add_bottom_bar(&bar);
        window.set_content(Some(&toolbar));
        window.set_default_widget(Some(&next));
        Self {
            window,
            library,
            shortcut,
            paste,
            paste_access,
            online,
            pages,
        }
    }

    pub fn present(&self, shortcut: Option<&str>, status: Option<&str>) {
        self.set_shortcut(shortcut, status);
        if !self.window.is_visible() {
            self.pages.landed_text.replace(None);
            self.pages.go(0);
            self.pages.update();
        }
        self.window.present();
    }

    pub fn window(&self) -> &adw::Window {
        &self.window
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    /// On the Try it page the opening shortcut opens the practice picker.
    pub fn waiting_for_shortcut(&self) -> bool {
        self.is_visible() && self.pages.step() == OnboardingStepId::Practice
    }

    /// The practice citation lands in the Try it page's sentence; false when
    /// Welcome isn't on that page, so a practice from elsewhere stays in the picker.
    pub fn practice_landed(&self, citation: &str) -> bool {
        if !self.waiting_for_shortcut() {
            return false;
        }
        self.pages.landed_text.replace(Some(citation.to_owned()));
        self.pages.update();
        self.window.present();
        true
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        show_shortcut(&self.shortcut, shortcut.or(status));
        self.pages.keys.replace(shortcut.map(str::to_owned));
        self.pages.update();
    }

    pub fn saved(&self, state: &SettingsResult) {
        self.library.saved(state);
        self.pages.found.set_visible(
            state
                .zotero_presence
                .as_ref()
                .is_some_and(|presence| !matches!(presence, ZoteroPresence::Absent)),
        );
        self.pages.update();
        if let Some(paste) = &self.paste {
            paste.confirm(&state.preferences.value(Preference::Paste));
        }
        if let Some(online) = &self.online {
            online.confirm(&state.preferences.value(Preference::OnlineActions));
        }
    }

    pub fn paste_access(&self, enabled: bool, ready: bool) {
        if let Some(access) = &self.paste_access {
            access.update(enabled, ready);
        }
    }

    pub fn unavailable(&self) {
        self.library.unavailable();
    }
}

/// One page: the hero, the title and one line, then the page's own rows,
/// centred and clamped as GNOME's first-run pages are.
fn page(hero: &gtk::Widget, title: &str, line: &str, content: &gtk::Box) -> gtk::Widget {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .valign(gtk::Align::Center)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    hero.set_margin_bottom(12);
    hero.set_halign(gtk::Align::Center);
    column.append(hero);
    column.append(
        &gtk::Label::builder()
            .label(title)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["title-1"])
            .accessible_role(gtk::AccessibleRole::Heading)
            .build(),
    );
    column.append(&dim(line));
    content.set_margin_top(12);
    column.append(content);
    let clamp = adw::Clamp::builder().maximum_size(440).child(&column).build();
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .vexpand(true)
        .child(&clamp)
        .build()
        .upcast()
}

fn dim(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(["dim-label"])
        .build()
}

/// A page's illustration: a large symbol in the accent colour.
fn symbol(name: &str) -> gtk::Widget {
    gtk::Image::builder()
        .icon_name(name)
        .pixel_size(64)
        .css_classes(["accent"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
        .upcast()
}

/// A sentence in a card, as a document shows it; the practice citation lands at its end.
fn sentence(text: &str, landed: &gtk::Label) -> gtk::Box {
    let card = gtk::Box::builder()
        .spacing(6)
        .css_classes(["card"])
        .halign(gtk::Align::Center)
        .build();
    let words = gtk::Label::builder()
        .label(text)
        .css_classes(["dim-label", "title-4"])
        .margin_top(14)
        .margin_bottom(14)
        .margin_start(18)
        .build();
    landed.set_margin_end(18);
    card.append(&words);
    card.append(landed);
    let caret = gtk::Separator::builder()
        .orientation(gtk::Orientation::Vertical)
        .css_classes(["accent"])
        .margin_top(14)
        .margin_bottom(14)
        .margin_end(18)
        .build();
    card.append(&caret);
    card
}

/// The keys worth knowing: each key in a keycap, then what it does.
fn tour(
    onboarding: &ibis_engine::settings::declaration::Onboarding,
    words: &BTreeMap<&'static str, String>,
) -> gtk::Grid {
    let grid = gtk::Grid::builder()
        .column_spacing(12)
        .row_spacing(10)
        .halign(gtk::Align::Center)
        .build();
    let text = |id: &str| words.get(id).cloned().unwrap_or_else(|| word(id));
    for (row, tip) in onboarding.tour.iter().enumerate() {
        let row = row as i32;
        if let Some(keys) = &tip.keys {
            let key = gtk::Label::builder()
                .label(keys)
                .css_classes(["ibis-keycap"])
                .halign(gtk::Align::End)
                .valign(gtk::Align::Start)
                .build();
            grid.attach(&key, 0, row, 1, 1);
        }
        let about = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        about.append(
            &gtk::Label::builder()
                .label(text(tip.title))
                .xalign(0.0)
                .css_classes(["heading"])
                .build(),
        );
        about.append(
            &gtk::Label::builder()
                .label(text(tip.line))
                .xalign(0.0)
                .wrap(true)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        grid.attach(&about, 1, row, 1, 1);
    }
    grid
}

/// Asks the Background portal to start Ibis at login, as Settings' switch does.
fn start_at_login(window: &adw::Window, reason: String) {
    let surface = window.surface();
    glib::spawn_future_local(async move {
        let parent = match surface {
            Some(surface) => crate::shortcut::Parent::export(surface).await,
            None => None,
        };
        let parent = parent.as_ref().map_or_else(String::new, crate::shortcut::Parent::identifier);
        // A refusal leaves the Settings switch off, where it can be tried again.
        let _ = crate::portal::request_login(&parent, true, &reason).await;
    });
}
