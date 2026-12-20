use super::*;
use crate::layout_tokens::{WELCOME_COLUMN, WELCOME_HEIGHT, WELCOME_WIDTH};
use ibis_core::contract::settings::{RecommendedState, SettingsRecommendedState, WritingPlace, ZoteroPresence};
use ibis_engine::settings::declaration::{OnboardingFactId, OnboardingPart, OnboardingStepId, OnboardingTip};

/// Welcome: the engine's seven pages in three parts, the same on every
/// system. Set up (hello, library), practice (a first citation in the real
/// picker over sample papers, then a few more moves) and make it yours
/// (where you write, everyday settings, ready). Each page is two columns
/// in a fixed window, so nothing scrolls: the left one teaches, the right
/// one sets something up or lets the person try it. The header bar names
/// the parts; a flat Back and a suggested Continue sit in the bottom bar.
/// Closing at any page leaves a working Ibis.
pub struct Welcome {
    window: adw::Window,
    pub library: LibraryRow,
    shortcut: adw::ActionRow,
    preferences: Vec<Rc<PreferenceRow>>,
    recommendation: Rc<Recommendation>,
    login_switch: Option<gtk::Switch>,
    pages: Rc<Pages>,
}

struct Recommendation {
    row: adw::SwitchRow,
    line: String,
    confirming: Rc<Cell<bool>>,
    outcomes: RefCell<Option<SettingsRecommendedState>>,
    login: Cell<Option<bool>>,
}

impl Recommendation {
    fn show(&self) {
        let outcomes = self.outcomes.borrow();
        let Some(outcomes) = outcomes.as_ref() else { return };
        let state = match self.login.get() {
            Some(true) => outcomes.login_on,
            Some(false) => outcomes.login_off,
            None => outcomes.login_unconfirmed,
        };
        self.confirming.set(true);
        self.row.set_active(state != RecommendedState::Off);
        self.confirming.set(false);
        self.row.set_subtitle(if state == RecommendedState::Customised {
            &outcomes.customised_text
        } else {
            &self.line
        });
    }
}

/// What the pages and their navigation share.
struct Pages {
    carousel: adw::Carousel,
    ids: Vec<OnboardingStepId>,
    parts: Vec<OnboardingPart>,
    skippable: Vec<bool>,
    /// Each part's name in the header, and its dots.
    header: Vec<(OnboardingPart, gtk::Label, Vec<gtk::Box>)>,
    back: gtk::Button,
    skip: gtk::Button,
    next: gtk::Button,
    found: gtk::Box,
    /// The first citation's steps: their marks tick as they happen.
    try_marks: Vec<gtk::Label>,
    first_step: gtk::Label,
    landed: gtk::Label,
    page_card: gtk::Box,
    try_button: gtk::Button,
    keep_open: gtk::Label,
    keys: RefCell<Option<String>>,
    opened: Cell<bool>,
    landed_text: RefCell<Option<String>>,
    places: RefCell<Vec<WritingPlace>>,
    words: BTreeMap<&'static str, String>,
    try_step: &'static str,
    try_step_button: &'static str,
    try_open: &'static str,
    try_again: &'static str,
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

    /// The first page after practice, where Skip Practice goes.
    fn after_practice(&self) -> usize {
        let last = self.parts.iter().rposition(|part| *part == OnboardingPart::Practice);
        last.map_or(self.index() + 1, |last| last + 1)
    }

    /// The header, the bottom bar and the first citation's ticks, from where the person is.
    fn update(&self) {
        let index = self.index();
        let last = index + 1 == self.ids.len();
        let part = self.parts.get(index).copied();
        for (id, label, dots) in &self.header {
            let current = Some(*id) == part;
            set_class(label, "dim-label", !current);
            set_class(label, "heading", current);
            let first = self.parts.iter().position(|shown| shown == id).unwrap_or_default();
            for (offset, dot) in dots.iter().enumerate() {
                let page = first + offset;
                set_class(dot, "ibis-dot-current", page == index);
                set_class(dot, "ibis-dot-done", page < index);
            }
        }
        self.back.set_visible(index > 0);
        let landed = self.landed_text.borrow().is_some();
        let skippable = self.skippable.get(index).copied().unwrap_or(false);
        self.skip.set_visible(skippable && !landed);
        let label = match self.step() {
            _ if last => self.finish,
            OnboardingStepId::Hello => "settings-welcome-get-started",
            _ => "onboarding-next",
        };
        self.next.set_label(&self.text(label));
        let keys = self.keys.borrow();
        self.first_step.set_label(&match keys.as_deref() {
            Some(keys) => self.text(self.try_step).replace("{IBIS_VALUE}", keys),
            None => self.text(self.try_step_button),
        });
        self.keep_open.set_label(keys.as_deref().unwrap_or_default());
        self.keep_open.set_visible(keys.is_some());
        let done = [self.opened.get() || landed, landed, landed];
        for (number, (mark, done)) in self.try_marks.iter().zip(done).enumerate() {
            // A done step's number turns into a tick, with a small pop.
            mark.set_label(&if done { "\u{2713}".to_owned() } else { (number + 1).to_string() });
            set_class(mark, "ibis-step-done", done);
        }
        self.landed.set_label(self.landed_text.borrow().as_deref().unwrap_or_default());
        self.landed.set_visible(landed);
        set_class(&self.page_card, "ibis-landed", landed);
        self.try_button
            .set_label(&self.text(if landed { self.try_again } else { self.try_open }));
    }

    fn text(&self, id: &str) -> String {
        self.words.get(id).cloned().unwrap_or_else(|| word(id))
    }
}

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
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
        use_recommended: impl Fn(bool) + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
    ) -> Self {
        let onboarding = &declaration.onboarding;
        let words = &declaration.words;
        let text = |id: &str| words.get(id).cloned().unwrap_or_else(|| word(id));
        // One fixed size on every system: the header bar sits above the page.
        let window = adw::Window::builder()
            .title(text(onboarding.title))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .resizable(false)
            .default_width(WELCOME_WIDTH as i32)
            .default_height(WELCOME_HEIGHT as i32 + 47)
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
        let skip = gtk::Button::builder()
            .label(text(onboarding.skip_practice))
            .css_classes(["flat"])
            .visible(false)
            .build();
        let next = gtk::Button::builder().css_classes(["suggested-action"]).build();
        let found = gtk::Box::builder()
            .spacing(design::GAP_RELATED)
            .halign(gtk::Align::Start)
            .css_classes(["ibis-found"])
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
        let landed = gtk::Label::builder()
            .css_classes(["ibis-landed-citation", "title-4"])
            .visible(false)
            .build();
        let try_button = gtk::Button::builder()
            .valign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .halign(gtk::Align::Start)
            .build();
        let keep_open = keycap("");

        // The header: each part's name over one dot per page.
        let parts = onboarding.steps.iter().map(|step| step.part).collect::<Vec<_>>();
        let strip = gtk::Box::builder()
            .spacing(design::GAP_PAGE)
            .halign(gtk::Align::Center)
            .build();
        let header = onboarding
            .parts
            .iter()
            .map(|part| {
                let column = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .spacing(design::GAP_TIGHT)
                    .build();
                let label = gtk::Label::new(Some(&text(part.title)));
                let dots_box = gtk::Box::builder()
                    .spacing(design::GAP_TIGHT)
                    .halign(gtk::Align::Center)
                    .build();
                let dots = parts
                    .iter()
                    .filter(|shown| **shown == part.id)
                    .map(|_| {
                        let dot = gtk::Box::builder()
                            .css_classes(["ibis-dot"])
                            .valign(gtk::Align::Center)
                            .accessible_role(gtk::AccessibleRole::Presentation)
                            .build();
                        dots_box.append(&dot);
                        dot
                    })
                    .collect::<Vec<_>>();
                column.append(&label);
                column.append(&dots_box);
                strip.append(&column);
                (part.id, label, dots)
            })
            .collect::<Vec<_>>();

        let try_marks = onboarding
            .try_steps
            .iter()
            .map(|_| {
                gtk::Label::builder()
                    .css_classes(["ibis-step"])
                    .valign(gtk::Align::Start)
                    .accessible_role(gtk::AccessibleRole::Presentation)
                    .build()
            })
            .collect::<Vec<_>>();
        let first_step = gtk::Label::builder().xalign(0.0).wrap(true).build();
        let page_card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .css_classes(["card", "ibis-practice-page"])
            .build();
        let pages = Rc::new(Pages {
            carousel: carousel.clone(),
            ids: onboarding.steps.iter().map(|step| step.id).collect(),
            parts,
            skippable: onboarding.steps.iter().map(|step| step.skippable).collect(),
            header,
            back: back.clone(),
            skip: skip.clone(),
            next: next.clone(),
            found: found.clone(),
            try_marks: try_marks.clone(),
            first_step: first_step.clone(),
            landed: landed.clone(),
            page_card: page_card.clone(),
            try_button: try_button.clone(),
            keep_open: keep_open.clone(),
            keys: RefCell::default(),
            opened: Cell::new(false),
            landed_text: RefCell::default(),
            places: RefCell::default(),
            words: words.clone(),
            try_step: onboarding.try_steps[0],
            try_step_button: onboarding.try_step_button,
            try_open: onboarding.try_open,
            try_again: onboarding.try_done_button,
            finish: onboarding.finish,
        });

        let library = LibraryRow::new(&onboarding.library, words, &window, select);
        let shortcut = opening_shortcut(&onboarding.shortcut, words);
        let try_practice: Rc<dyn Fn()> = Rc::new(try_practice);
        let select_preference: Rc<dyn Fn(Preference, PreferenceValue)> = Rc::new(select_preference);
        let choose_places: Rc<dyn Fn(Vec<WritingPlace>)> = Rc::new(choose_places);
        let mut preferences = Vec::new();
        let bundle = &onboarding.recommended;
        let recommended = adw::SwitchRow::builder()
            .title(text(bundle.title))
            .subtitle(text(bundle.line))
            .active(true)
            .build();
        let confirming = Rc::new(Cell::new(false));
        let recommendation = Rc::new(Recommendation {
            row: recommended.clone(),
            line: text(bundle.line),
            confirming: confirming.clone(),
            outcomes: RefCell::default(),
            login: Cell::new(None),
        });
        // Open at Login is the system's, so the app flips its switch with the rest.
        let login_switch: Rc<RefCell<Option<gtk::Switch>>> = Rc::default();
        recommended.connect_active_notify(glib::clone!(
            #[strong]
            confirming,
            #[strong]
            login_switch,
            move |row| {
                if !confirming.get() {
                    use_recommended(row.is_active());
                    if let Some(switch) = login_switch.borrow().as_ref() {
                        switch.set_active(row.is_active());
                    }
                }
            }
        ));
        for step in &onboarding.steps {
            let title = text(step.title);
            let line = text(step.line);
            // The left column teaches; the right one is the page's own rows.
            let teach = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(design::GAP_GROUP)
                .build();
            let content = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(design::GAP_GROUP)
                .valign(gtk::Align::Center)
                .build();
            let hero: gtk::Widget = match step.id {
                OnboardingStepId::Hello => {
                    content.append(&found);
                    let facts = boxed_list();
                    for fact in &onboarding.facts {
                        let row = adw::ActionRow::builder()
                            .title(text(fact.title))
                            .subtitle(text(fact.line))
                            .use_markup(false)
                            .build();
                        row.add_prefix(&row_symbol(match fact.id {
                            OnboardingFactId::Library => "accessories-dictionary-symbolic",
                            OnboardingFactId::Anywhere => "input-keyboard-symbolic",
                            OnboardingFactId::Local => "computer-symbolic",
                        }));
                        facts.append(&row);
                    }
                    content.append(&facts);
                    crate::icons::mark_image(96).upcast()
                }
                OnboardingStepId::Library => {
                    teach.append(&dim(&text(onboarding.hello_note)));
                    content.append(&library.choices(&window, words, onboarding).group);
                    content.append(&library.found);
                    symbol("accessories-dictionary-symbolic")
                }
                OnboardingStepId::Practice => {
                    // Numbered steps that tick as they happen.
                    let list = gtk::Grid::builder()
                        .row_spacing(design::GAP_GROUP)
                        .column_spacing(design::GAP_GROUP)
                        .build();
                    for (row, (id, mark)) in onboarding.try_steps.iter().zip(&try_marks).enumerate() {
                        list.attach(mark, 0, row as i32, 1, 1);
                        let label = if row == 0 {
                            first_step.clone()
                        } else {
                            gtk::Label::builder().label(text(id)).xalign(0.0).wrap(true).build()
                        };
                        list.attach(&label, 1, row as i32, 1, 1);
                    }
                    teach.append(&list);
                    // A page of a document: the citation lands at the caret.
                    let sentence = gtk::Box::builder().spacing(design::GAP_RELATED).build();
                    sentence.append(
                        &gtk::Label::builder()
                            .label(text(onboarding.try_sentence))
                            .css_classes(["title-4", "ibis-serif"])
                            .wrap(true)
                            .xalign(0.0)
                            .build(),
                    );
                    sentence.append(&landed);
                    sentence.append(
                        &gtk::Separator::builder()
                            .orientation(gtk::Orientation::Vertical)
                            .css_classes(["accent", "ibis-caret"])
                            .build(),
                    );
                    page_card.append(&sentence);
                    content.append(&page_card);
                    try_button.connect_clicked(glib::clone!(
                        #[strong]
                        try_practice,
                        #[weak]
                        pages,
                        move |_| {
                            pages.landed_text.replace(None);
                            pages.opened.set(true);
                            pages.update();
                            try_practice();
                        }
                    ));
                    content.append(&try_button);
                    let group = adw::PreferencesGroup::new();
                    group.add(&shortcut);
                    content.append(&group);
                    symbol("edit-paste-symbolic")
                }
                OnboardingStepId::Moves => {
                    content.append(&tips(&onboarding.moves, words));
                    let again = gtk::Button::builder()
                        .label(text(onboarding.try_open))
                        .css_classes(["pill"])
                        .halign(gtk::Align::Start)
                        .build();
                    again.connect_clicked(glib::clone!(
                        #[strong]
                        try_practice,
                        move |_| try_practice()
                    ));
                    content.append(&again);
                    symbol("input-keyboard-symbolic")
                }
                OnboardingStepId::Writing => {
                    let list = boxed_list();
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
                        list.append(&row);
                    }
                    content.append(&list);
                    teach.append(&dim(&text(onboarding.writing_footer)));
                    let group = adw::PreferencesGroup::new();
                    for row in &onboarding.integrations {
                        if let Control::Integration { app } = row.control {
                            group.add(&integration_row(app, row, words, &window));
                        } else if let Control::Action { button } = row.control
                            && let Binding::OpenLink { url } = row.binding
                        {
                            group.add(&link_row(row, words, url, button));
                        }
                    }
                    let title = text(onboarding.integrations_title);
                    let dialog = integration_dialog(&title, &group);
                    let open = gtk::Button::builder().label(title).halign(gtk::Align::Start).build();
                    open.connect_clicked(glib::clone!(
                        #[weak]
                        window,
                        move |_| dialog.present(Some(&window))
                    ));
                    teach.append(&open);
                    symbol("document-edit-symbolic")
                }
                OnboardingStepId::Settings => {
                    // One switch for the lot, then each of its settings with why it
                    // helps, then what most people never need, named but left off.
                    let main = boxed_list();
                    main.append(&recommended);
                    content.append(&main);
                    let group = boxed_list();
                    for row in &bundle.rows {
                        if let Binding::Native {
                            key: ibis_engine::settings::declaration::Native::LoginItem,
                        } = row.binding
                        {
                            let weak = Rc::downgrade(&recommendation);
                            let report = Rc::new(move |actual| {
                                if let Some(view) = weak.upgrade() {
                                    view.login.set(actual);
                                    view.show();
                                }
                            });
                            let shown = login::row(row, words, &window, report);
                            login_switch.replace(shown.activatable_widget().and_downcast::<gtk::Switch>());
                            group.append(&shown);
                        } else if let Some(shown) = PreferenceRow::new(row, words, select_preference.clone()) {
                            group.append(&shown.row);
                            preferences.push(shown);
                        }
                    }
                    content.append(&group);
                    let extras = bundle
                        .extras
                        .iter()
                        .map(|row| text(row.label))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let more = adw::ActionRow::builder()
                        .title(text(bundle.extras_title))
                        .subtitle(extras)
                        .use_markup(false)
                        .build();
                    more.add_css_class("dim-label");
                    let list = boxed_list();
                    list.append(&more);
                    content.append(&list);
                    symbol("emblem-system-symbolic")
                }
                OnboardingStepId::Ready => {
                    // The opening shortcut first, then the engine's keys to keep.
                    let list = boxed_list();
                    let open = adw::ActionRow::builder()
                        .title(text("picker-native-open"))
                        .subtitle(text(onboarding.home))
                        .use_markup(false)
                        .build();
                    keep_open.set_valign(gtk::Align::Center);
                    open.add_suffix(&keep_open);
                    list.append(&open);
                    for tip in &onboarding.keep {
                        list.append(&tip_row(tip, words));
                    }
                    content.append(&list);
                    teach.append(&dim(&text(onboarding.ready_help)));
                    crate::icons::mark_image(72).upcast()
                }
            };
            carousel.append(&page(&hero, &title, &line, &teach, &content));
        }

        back.connect_clicked(glib::clone!(
            #[weak]
            pages,
            move |_| pages.go(pages.index().saturating_sub(1))
        ));
        skip.connect_clicked(glib::clone!(
            #[weak]
            pages,
            move |_| pages.go(pages.after_practice())
        ));
        next.connect_clicked(glib::clone!(
            #[weak]
            pages,
            #[weak]
            window,
            #[strong]
            choose_places,
            move |_| {
                let index = pages.index();
                if index + 1 >= pages.ids.len() {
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

        let ends = gtk::Box::builder().spacing(design::GAP_RELATED).build();
        ends.append(&skip);
        ends.append(&next);
        let bar = gtk::CenterBox::builder()
            .start_widget(&back)
            .end_widget(&ends)
            .margin_top(design::GAP_GROUP)
            .margin_bottom(design::GAP_SECTION)
            .margin_start(design::GAP_PAGE)
            .margin_end(design::GAP_PAGE)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::builder().title_widget(&strip).build());
        toolbar.set_content(Some(&carousel));
        toolbar.add_bottom_bar(&bar);
        window.set_content(Some(&toolbar));
        window.set_default_widget(Some(&next));
        gtk::prelude::GtkWindowExt::set_focus(&window, Some(&next));
        Self {
            window,
            library,
            shortcut,
            preferences,
            recommendation,
            login_switch: login_switch.borrow().clone(),
            pages,
        }
    }

    pub fn present(&self, shortcut: Option<&str>, status: Option<&str>) {
        self.set_shortcut(shortcut, status);
        if !self.window.is_visible() {
            self.pages.landed_text.replace(None);
            self.pages.opened.set(false);
            self.pages.go(0);
            self.pages.update();
        }
        self.window.present();
    }

    pub fn window(&self) -> &adw::Window {
        &self.window
    }

    pub fn apply_login_default_once(&self) {
        let Some(switch) = &self.login_switch else { return };
        if std::env::var_os("IBIS_TEST_PROFILE").is_some() {
            return;
        }
        // Use the normal portal request. A denial or later opt-out must survive relaunch.
        let folder = glib::user_state_dir().join(crate::application_id());
        if std::fs::create_dir_all(&folder).is_ok()
            && std::fs::File::create_new(folder.join("login-default-applied")).is_ok()
        {
            switch.set_active(true);
        }
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    /// On the practice pages the opening shortcut opens the practice picker.
    pub fn waiting_for_shortcut(&self) -> bool {
        self.is_visible() && matches!(self.pages.step(), OnboardingStepId::Practice | OnboardingStepId::Moves)
    }

    /// The practice picker opened from Welcome: the first step ticks.
    pub fn practice_opened(&self) {
        self.pages.opened.set(true);
        self.pages.update();
    }

    /// The practice citation lands in the first citation's page; false when
    /// Welcome isn't on a practice page, so a practice from elsewhere stays in the picker.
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
        for preference in &self.preferences {
            preference.confirm(&state.preferences.value(preference.key));
        }
        self.recommendation.outcomes.replace(Some(state.recommended.clone()));
        self.recommendation.show();
    }

    pub fn rejected_preference(&self) {
        for preference in &self.preferences {
            preference.reject();
        }
        self.recommendation.show();
    }

    pub fn unavailable(&self) {
        self.library.unavailable();
    }
}

/// One page: the hero, title and line over what it teaches on the left, the
/// page's own rows on the right. A fixed window, so the page never scrolls.
fn page(hero: &gtk::Widget, title: &str, line: &str, teach: &gtk::Box, content: &gtk::Box) -> gtk::Widget {
    let left = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .valign(gtk::Align::Center)
        .width_request(WELCOME_COLUMN as i32)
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
    // Two equal columns, so every page balances the same way.
    let columns = gtk::Box::builder()
        .homogeneous(true)
        .spacing(design::GAP_PAGE + design::GAP_GROUP)
        .margin_top(design::GAP_GROUP)
        .margin_bottom(design::GAP_GROUP)
        .margin_start(design::GAP_PAGE + design::GAP_GROUP)
        .margin_end(design::GAP_PAGE + design::GAP_GROUP)
        .build();
    columns.append(&left);
    columns.append(content);
    columns.upcast()
}

fn dim(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build()
}

fn boxed_list() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build()
}

/// A page's illustration: a large symbol in the accent colour.
fn symbol(name: &str) -> gtk::Widget {
    gtk::Image::builder()
        .icon_name(name)
        .pixel_size(48)
        .css_classes(["accent"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
        .upcast()
}

fn row_symbol(name: &str) -> gtk::Image {
    gtk::Image::builder()
        .icon_name(name)
        .css_classes(["accent"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
}

fn keycap(keys: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(keys)
        .css_classes(["ibis-keycap"])
        .valign(gtk::Align::Center)
        .build()
}

/// One key: what it does, then its keycap.
fn tip_row(tip: &OnboardingTip, words: &BTreeMap<&'static str, String>) -> adw::ActionRow {
    let text = |id: &str| words.get(id).cloned().unwrap_or_else(|| word(id));
    let row = adw::ActionRow::builder()
        .title(text(tip.title))
        .subtitle(text(tip.line))
        .use_markup(false)
        .build();
    if let Some(keys) = &tip.keys {
        row.add_suffix(&keycap(keys));
    }
    row
}

/// The moves to try, each with its key.
fn tips(tips: &[OnboardingTip], words: &BTreeMap<&'static str, String>) -> gtk::ListBox {
    let list = boxed_list();
    for tip in tips {
        list.append(&tip_row(tip, words));
    }
    list
}
