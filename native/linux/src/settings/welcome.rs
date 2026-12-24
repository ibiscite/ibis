use super::*;
use crate::layout_tokens::{WELCOME_HEIGHT, WELCOME_MARK, WELCOME_SIDE_PERCENT, WELCOME_WIDTH};
use ibis_core::contract::settings::{FoundLibrary, SettingsLibrarySource, WritingPlace};
use ibis_engine::settings::declaration::{Onboarding, OnboardingStep, OnboardingStepId, RowId};

const LEFT: i32 = (WELCOME_WIDTH * WELCOME_SIDE_PERCENT / 100) as i32;
/// Below this width, counted in text sizes, the two sides no longer fit beside each other.
const STACKED: f64 = 640.0;

/// Four steps, each with something to read or watch on one side and its
/// controls on the other. The buttons stay outside what may scroll.
pub struct Welcome {
    window: adw::Window,
    pages: adw::Carousel,
    libraries: Libraries,
    practice: Practice,
    writing: Rc<Writing>,
    settings: Recommended,
    /// Buttons and progress follow the step, the practice and the library.
    refresh: Rc<dyn Fn()>,
    first_run: Rc<Cell<bool>>,
}

#[derive(Clone, Copy)]
pub enum WelcomeAction {
    Practice,
    Finish,
}

type Words = BTreeMap<&'static str, String>;

fn text(words: &Words, id: &str) -> String {
    words.get(id).cloned().unwrap_or_else(|| word(id))
}

impl Welcome {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: &Declaration,
        select: impl Fn(LibraryChoice) + 'static,
        action: impl Fn(WelcomeAction) + 'static,
        choose_places: impl Fn(Vec<WritingPlace>) + 'static,
        select_preference: impl Fn(Preference, PreferenceValue) + 'static,
        recommend: impl Fn(bool, bool) + 'static,
    ) -> Self {
        let onboarding = &declaration.onboarding;
        let words = &declaration.words;
        let window = adw::Window::builder()
            .title(text(words, onboarding.title))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .default_width(in_text(WELCOME_WIDTH))
            .default_height(in_text(WELCOME_HEIGHT))
            .build();
        window.set_application(parent.application().as_ref());
        crate::keys::close_on_escape(&window);

        let libraries = Libraries::new(&window, onboarding, words, Rc::new(select));
        let practice = Practice::new(onboarding, words);
        let writing = Writing::new(&window, onboarding, words, choose_places);
        let settings = Recommended::new(&window, onboarding, words, Rc::new(select_preference), recommend);
        // Large text puts the two sides under each other; only then may a step scroll.
        let stacked = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            STACKED,
            adw::LengthUnit::Sp,
        ));
        let pages = adw::Carousel::builder().interactive(false).vexpand(true).build();
        for step in &onboarding.steps {
            let (hero, beside, controls): (gtk::Widget, &gtk::Box, &gtk::Box) = match step.id {
                OnboardingStepId::Library => (bird(), &libraries.beside, &libraries.controls),
                OnboardingStepId::Practice => (symbol("edit-paste-symbolic"), &practice.beside, &practice.controls),
                OnboardingStepId::Writing => (symbol("document-edit-symbolic"), &writing.beside, &writing.controls),
                OnboardingStepId::Settings => (
                    symbol("preferences-system-symbolic"),
                    &settings.beside,
                    &settings.controls,
                ),
            };
            let heading = heading(&text(words, step.title), &text(words, step.line));
            let heading: gtk::Widget = if step.id == OnboardingStepId::Practice {
                practice.heading.add_child(&heading);
                practice.heading.set_visible_child(&heading);
                practice.heading.clone().upcast()
            } else {
                heading.upcast()
            };
            pages.append(&page(&stacked, &hero, &heading, beside, controls));
        }

        let progress = adw::WindowTitle::new("", "");
        let back = gtk::Button::with_label(&text(words, "onboarding-back"));
        let close = gtk::Button::with_label(&text(words, "onboarding-card-close"));
        let other = gtk::Button::new();
        let next = gtk::Button::builder().css_classes(["suggested-action"]).build();
        close.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| window.close()
        ));

        let first_run = Rc::new(Cell::new(false));
        let labels: Vec<_> = onboarding
            .steps
            .iter()
            .map(|step: &OnboardingStep| (step.id, text(words, step.next), step.other.map(|id| text(words, id))))
            .collect();
        let steps: Vec<_> = labels.iter().map(|(id, ..)| *id).collect();
        let step_words = text(words, "onboarding-progress");
        let try_open = text(words, onboarding.try_open);
        let try_again = text(words, onboarding.try_again);
        let choose = text(words, onboarding.choose);
        let refresh: Rc<dyn Fn()> = Rc::new(glib::clone!(
            #[weak]
            pages,
            #[weak]
            progress,
            #[weak]
            back,
            #[weak]
            other,
            #[weak]
            next,
            #[strong(rename_to = landed)]
            practice.landed,
            #[strong]
            first_run,
            move || {
                let index = current(&pages);
                let (id, onward, aside) = &labels[index];
                // Practice goes forward by practising, and the end goes back when nothing is chosen.
                let (onward, aside) = match id {
                    OnboardingStepId::Practice if landed.get() => (onward, Some(&try_again)),
                    OnboardingStepId::Practice => (&try_open, aside.as_ref()),
                    OnboardingStepId::Settings if first_run.get() => (&choose, Some(onward)),
                    _ => (onward, aside.as_ref()),
                };
                next.set_label(onward);
                other.set_visible(aside.is_some());
                if let Some(aside) = aside {
                    other.set_label(aside);
                }
                back.set_sensitive(index > 0);
                progress.set_title(
                    &step_words
                        .replace("{IBIS_VALUE}", &(index + 1).to_string())
                        .replace("{IBIS_COUNT}", &labels.len().to_string()),
                );
            }
        ));
        pages.connect_page_changed(glib::clone!(
            #[strong]
            refresh,
            move |_, _| refresh()
        ));

        let go = |pages: &adw::Carousel, index: usize| pages.scroll_to(&pages.nth_page(index as u32), false);
        back.connect_clicked(glib::clone!(
            #[weak]
            pages,
            move |_| go(&pages, current(&pages).saturating_sub(1))
        ));
        // Both buttons: whether this is the way on, then what the step makes of it.
        let press = Rc::new(glib::clone!(
            #[weak]
            pages,
            #[strong(rename_to = landed)]
            practice.landed,
            #[strong]
            first_run,
            move |onward: bool| {
                let index = current(&pages);
                match steps[index] {
                    // Try It goes on until a citation lands; then Continue does.
                    OnboardingStepId::Practice if onward != landed.get() => action(WelcomeAction::Practice),
                    OnboardingStepId::Settings => {
                        // Also where the next opening starts.
                        go(&pages, 0);
                        if onward != first_run.get() {
                            action(WelcomeAction::Finish);
                        }
                    }
                    _ => go(&pages, index + 1),
                }
            }
        ));
        next.connect_clicked(glib::clone!(
            #[strong]
            press,
            move |_| press(true)
        ));
        other.connect_clicked(move |_| press(false));

        let header = adw::HeaderBar::builder()
            .title_widget(&progress)
            .show_end_title_buttons(false)
            .build();
        header.pack_end(&close);
        let bar = gtk::ActionBar::new();
        bar.pack_start(&back);
        bar.pack_end(&next);
        bar.pack_end(&other);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&pages));
        toolbar.add_bottom_bar(&bar);
        window.set_content(Some(&toolbar));
        window.add_breakpoint(stacked);
        window.set_default_widget(Some(&next));
        gtk::prelude::GtkWindowExt::set_focus(&window, Some(&next));
        refresh();
        Self {
            window,
            pages,
            libraries,
            practice,
            writing,
            settings,
            refresh,
            first_run,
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
        self.is_visible() && current(&self.pages) == self.practice.index
    }

    pub fn practice_opened(&self) {
        self.pages
            .scroll_to(&self.pages.nth_page(self.practice.index as u32), false);
        self.practice.opened();
        (self.refresh)();
    }

    pub fn practice_landed(&self, citation: &str) -> bool {
        if !self.waiting_for_shortcut() {
            return false;
        }
        self.practice.landed(citation);
        (self.refresh)();
        self.window.present();
        true
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        self.settings.set_shortcut(shortcut, status);
    }

    pub fn saved(&self, state: &SettingsResult) {
        self.first_run.set(state.first_run);
        self.libraries.saved(state);
        self.settings.saved(state);
        (self.refresh)();
    }

    pub fn reject_library(&self, text: &str) {
        self.libraries.reject(text);
    }

    pub fn writing_finished(&self, saved: Option<Vec<WritingPlace>>) {
        self.writing.finished(saved);
    }

    pub fn rejected_preference(&self) {
        self.settings.rejected();
    }

    pub fn unavailable(&self) {
        if !self.writing.rows.is_sensitive() {
            self.writing_finished(None);
        }
        self.libraries.reject(&word("settings-read-failed"));
    }
}

/// Step 1: the library in use, and the ones already on this computer.
struct Libraries {
    beside: gtk::Box,
    controls: gtk::Box,
    using: adw::ActionRow,
    using_icon: gtk::Image,
    /// In place of a name and its state while nothing is chosen.
    none: String,
    later: String,
    problem: adw::ActionRow,
    choices: adw::PreferencesGroup,
    manager: gtk::Box,
    /// Each way to a library, with the file of one found on this computer.
    rows: RefCell<Vec<(Option<String>, adw::ActionRow)>>,
    found_limit: usize,
    window: adw::Window,
    select: Rc<dyn Fn(LibraryChoice)>,
    /// A choice was made here and its library is not shown yet.
    chosen: Rc<Cell<bool>>,
}

impl Libraries {
    fn new(window: &adw::Window, onboarding: &Onboarding, words: &Words, select: Rc<dyn Fn(LibraryChoice)>) -> Self {
        let chosen = Rc::new(Cell::new(false));
        let select: Rc<dyn Fn(LibraryChoice)> = Rc::new(glib::clone!(
            #[strong]
            chosen,
            move |choice| {
                chosen.set(!matches!(choice, LibraryChoice::ZoteroWeb));
                select(choice);
            }
        ));
        let none = text(words, onboarding.library_none);
        let later = text(words, onboarding.library_later);
        let using = adw::ActionRow::builder()
            .title(&none)
            .subtitle(&later)
            .use_markup(false)
            .build();
        let using_icon = symbol_small("radio-symbolic");
        using.add_prefix(&using_icon);
        let problem = adw::ActionRow::builder().use_markup(false).visible(false).build();
        let group = adw::PreferencesGroup::builder()
            .title(text(words, onboarding.library_title))
            .build();
        group.add(&using);
        group.add(&problem);
        let choices = adw::PreferencesGroup::builder()
            .title(text(words, onboarding.choices_title))
            .visible(false)
            .build();
        let libraries = Self {
            beside: column(),
            controls: column(),
            using,
            using_icon,
            none,
            later,
            problem,
            choices,
            manager: gtk::Box::new(gtk::Orientation::Vertical, 0),
            rows: RefCell::default(),
            found_limit: onboarding.found_limit,
            window: window.clone(),
            select,
            chosen,
        };
        libraries.beside.append(&group);
        libraries.controls.append(&libraries.choices);
        libraries.controls.append(&libraries.manager);
        libraries
    }

    fn saved(&self, state: &SettingsResult) {
        self.problem.set_visible(false);
        self.choices.set_sensitive(true);
        self.using_icon.set_icon_name(Some(if state.libraries.is_empty() {
            "radio-symbolic"
        } else {
            "object-select-symbolic"
        }));
        if let Some(library) = state.libraries.first() {
            self.using.set_title(&library.name);
            self.using.set_subtitle(&library.status);
            self.using.set_tooltip_text(library.file.as_deref());
        } else {
            self.using.set_title(&self.none);
            self.using.set_subtitle(&self.later);
            self.using.set_tooltip_text(None);
        }
        // Only a discovery read lists the choices; a later save keeps them.
        if let Some(sheet) = &state.library_sources {
            let found = state.found_libraries.as_deref().unwrap_or_default();
            self.list(found, sheet, &state.library_extensions);
        }
        // The library in use leaves the list.
        let used = state.libraries.first().and_then(|library| library.file.as_ref());
        let mut found = 0;
        for (file, row) in self.rows.borrow().iter() {
            let shown = file.is_none() || (file.as_ref() != used && found < self.found_limit);
            found += usize::from(shown && file.is_some());
            row.set_visible(shown);
        }
        // The pressed choice leaves the list, so say what is in use and move on.
        if self.chosen.take() {
            self.using.upcast_ref::<gtk::Widget>().announce(
                &format!("{}. {}", self.using.title(), self.using.subtitle().unwrap_or_default()),
                gtk::AccessibleAnnouncementPriority::Medium,
            );
            if let Some(next) = self.window.default_widget() {
                next.grab_focus();
            }
        }
    }

    fn list(&self, found: &[FoundLibrary], sheet: &SettingsLibrarySources, extensions: &[String]) {
        for (_, row) in self.rows.take() {
            self.choices.remove(&row);
        }
        let offer = |source: &SettingsLibrarySource| {
            use SettingsLibrarySourceId::*;
            let id = source.id;
            // A file dialog answers here: what was chosen, or why it could not be.
            let answer = {
                let (select, problem) = (Rc::clone(&self.select), self.problem.clone());
                move |choice: FileChoice, library: fn(String) -> LibraryChoice| match choice {
                    FileChoice::Selected(path) => select(library(path)),
                    FileChoice::Dismissed => {}
                    FileChoice::Unavailable => show_problem(&problem, "settings-choice-failed"),
                }
            };
            let ask = glib::clone!(
                #[weak(rename_to = window)]
                self.window,
                #[weak(rename_to = problem)]
                self.problem,
                #[strong]
                answer,
                #[to_owned]
                extensions,
                #[strong(rename_to = new_file)]
                sheet.new_file,
                move |folder: bool| {
                    problem.set_visible(false);
                    let answer = answer.clone();
                    if folder {
                        choose_folder(&window, move |choice| answer(choice, LibraryChoice::File));
                    } else if id == NewFile {
                        start_file(&window, &new_file, move |choice| answer(choice, LibraryChoice::New));
                    } else {
                        choose_file(&window, &extensions, None, move |choice| {
                            answer(choice, LibraryChoice::File)
                        });
                    }
                }
            );
            let select = Rc::clone(&self.select);
            let row = self.choice(
                source_icon(id),
                &source.label,
                &source.line,
                None,
                glib::clone!(
                    #[strong]
                    ask,
                    move || match id {
                        Zotero => select(LibraryChoice::Zotero),
                        PreviousZotero => select(LibraryChoice::PreviousZotero),
                        ZoteroWeb => select(LibraryChoice::ZoteroWeb),
                        File | NewFile => ask(false),
                    }
                ),
            );
            if id == File {
                folder_button(&row).connect_clicked(move |_| ask(true));
            }
        };
        // A Zotero found here goes before the files found here.
        sheet.sources.iter().filter(|source| source.first).for_each(offer);
        for library in found {
            let file = library.file.clone();
            let select = Rc::clone(&self.select);
            self.choice(
                "folder-documents-symbolic",
                &library.name,
                &library.found_in,
                Some(&library.file),
                move || {
                    select(LibraryChoice::File(file.clone()));
                },
            );
        }
        sheet.sources.iter().filter(|source| !source.first).for_each(offer);
        self.choices.set_visible(!self.rows.borrow().is_empty());
        while let Some(old) = self.manager.first_child() {
            self.manager.remove(&old);
        }
        self.manager.append(&manager_line(&sheet.manager));
    }

    fn choice(
        &self,
        icon: &str,
        title: &str,
        line: &str,
        file: Option<&str>,
        chosen: impl Fn() + 'static,
    ) -> adw::ActionRow {
        let row = way_row(icon, title, line);
        row.set_tooltip_text(file);
        row.connect_activated(move |_| chosen());
        self.choices.add(&row);
        self.rows.borrow_mut().push((file.map(str::to_owned), row.clone()));
        row
    }

    fn reject(&self, text: &str) {
        self.chosen.set(false);
        self.problem.set_title(text);
        self.problem.set_visible(true);
        self.problem
            .upcast_ref::<gtk::Widget>()
            .announce(text, gtk::AccessibleAnnouncementPriority::Medium);
    }
}

/// Step 2: three things to do, ticked once they have happened, and the
/// sentence the citation lands in.
struct Practice {
    beside: gtk::Box,
    controls: gtk::Box,
    /// The step's title and line, and what they say once the citation lands. A stack
    /// is as tall as the taller of them, so the steps below keep their place.
    heading: gtk::Stack,
    done: gtk::Box,
    index: usize,
    landed: Rc<Cell<bool>>,
    steps: Vec<Tick>,
    sentence: Sentence,
    more: gtk::Widget,
}

impl Practice {
    fn new(onboarding: &Onboarding, words: &Words) -> Self {
        let beside = column();
        let steps: Vec<_> = onboarding
            .try_steps
            .iter()
            .enumerate()
            .map(|(index, step)| {
                let title = text(words, step.title).replace("{IBIS_VALUE}", step.key.as_deref().unwrap_or_default());
                let tick = Tick::new(index + 1, title);
                beside.append(&tick.row);
                tick
            })
            .collect();
        let controls = column();
        let sentence = Sentence::new(text(words, onboarding.try_sentence));
        sentence.show(None);
        controls.append(&sentence.card);
        let more = adw::ExpanderRow::builder()
            .title(text(words, onboarding.moves_title))
            .build();
        for tip in &onboarding.moves {
            let row = adw::ActionRow::builder()
                .title(text(words, tip.title))
                .subtitle(text(words, tip.line))
                .use_markup(false)
                .build();
            if let Some(keys) = &tip.keys {
                row.add_suffix(&keycap(keys));
            }
            more.add_row(&row);
        }
        let group = adw::PreferencesGroup::builder().visible(false).build();
        group.add(&more);
        controls.append(&group);
        let done = heading(
            &text(words, onboarding.try_done_title),
            &text(words, onboarding.try_done),
        );
        let heading = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .build();
        heading.add_child(&done);
        Self {
            beside,
            controls,
            heading,
            done,
            index: onboarding
                .steps
                .iter()
                .position(|step| step.id == OnboardingStepId::Practice)
                .expect("OnboardingStepId::Practice"),
            landed: Rc::default(),
            steps,
            sentence,
            more: group.upcast(),
        }
    }

    fn opened(&self) {
        if !self.landed.get()
            && let Some(step) = self.steps.first()
        {
            step.done();
        }
    }

    fn landed(&self, citation: &str) {
        self.landed.set(true);
        self.steps.iter().for_each(Tick::done);
        self.heading.set_visible_child(&self.done);
        self.sentence.show(Some(citation));
        self.more.set_visible(true);
        self.sentence.announce();
    }
}

/// A numbered step whose number turns into a tick.
struct Tick {
    row: gtk::Box,
    mark: gtk::Stack,
    title: String,
}

impl Tick {
    fn new(number: usize, title: String) -> Self {
        let mark = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let digit = gtk::Label::builder()
            .label(number.to_string())
            .css_classes(["ibis-keycap"])
            .build();
        mark.add_named(&digit, Some("number"));
        let tick = symbol_small("object-select-symbolic");
        tick.add_css_class("success");
        mark.add_named(&tick, Some("done"));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
        row.append(&mark);
        row.append(&label(&title));
        Self { row, mark, title }
    }

    fn done(&self) {
        if self.mark.visible_child_name().as_deref() == Some("done") {
            return;
        }
        self.mark.set_visible_child_name("done");
        self.row.announce(
            &format!("{}. {}", self.title, word("settings-welcome-finish")),
            gtk::AccessibleAnnouncementPriority::Low,
        );
    }
}

/// A line of someone's document, with the citation in it.
struct Sentence {
    card: gtk::Box,
    label: gtk::Label,
    words: String,
}

impl Sentence {
    fn new(words: String) -> Self {
        let label = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .selectable(true)
            .can_focus(false)
            .css_classes(["ibis-sample", "ibis-sentence"])
            .margin_top(design::GAP_SECTION)
            .margin_bottom(design::GAP_SECTION)
            .margin_start(design::GAP_SECTION)
            .margin_end(design::GAP_SECTION)
            .build();
        let card = gtk::Box::builder().css_classes(["card"]).build();
        card.append(&label);
        Self { card, label, words }
    }

    fn show(&self, citation: Option<&str>) {
        let before = self.words.split(['\u{2068}', '{']).next().unwrap_or_default();
        let Some(citation) = citation else {
            self.label.set_attributes(None);
            self.label.set_label(&format!("{}…", before.trim_end()));
            return;
        };
        let words = self.words.replace("{IBIS_VALUE}", citation);
        let start = words.find(citation).unwrap_or_default() as u32;
        let end = start + citation.len() as u32;
        // The accent marks what Ibis put in, in the shade that reads as text.
        let style = adw::StyleManager::default();
        let accent = style.accent_color().to_standalone_rgba(style.is_dark());
        let part = |value: f32| (f64::from(value) * f64::from(u16::MAX)) as u16;
        let mut colour =
            gtk::pango::AttrColor::new_foreground(part(accent.red()), part(accent.green()), part(accent.blue()));
        colour.set_start_index(start);
        colour.set_end_index(end);
        let attributes = gtk::pango::AttrList::new();
        attributes.insert(colour);
        self.label.set_label(&words);
        self.label.set_attributes(Some(&attributes));
    }

    fn announce(&self) {
        self.label
            .announce(&self.label.label(), gtk::AccessibleAnnouncementPriority::Medium);
    }
}

/// Step 3: where the person writes, how a citation looks there, and what it needs.
struct Writing {
    beside: gtk::Box,
    controls: gtk::Box,
    rows: adw::PreferencesGroup,
    places: Rc<RefCell<Vec<WritingPlace>>>,
    /// The place last pressed, where focus returns once its save ends.
    pressed: Rc<Cell<Option<WritingPlace>>>,
    /// The chosen place whose setup was asked for, in place of the latest one.
    asked: Rc<Cell<Option<WritingPlace>>>,
    options: Vec<Place>,
    sentence: Sentence,
    line: gtk::Label,
}

struct Place {
    id: WritingPlace,
    check: gtk::CheckButton,
    example: String,
    line: String,
    /// What it needs set up, and the button that shows it.
    setup: Option<(adw::PreferencesGroup, gtk::Button)>,
}

impl Writing {
    fn new(
        window: &adw::Window,
        onboarding: &Onboarding,
        words: &Words,
        choose: impl Fn(Vec<WritingPlace>) + 'static,
    ) -> Rc<Self> {
        let beside = column();
        let sentence = Sentence::new(text(words, onboarding.try_sentence));
        let line = dim("");
        let caption = label(&text(words, onboarding.preview_title));
        caption.add_css_class("heading");
        beside.append(&caption);
        beside.append(&sentence.card);
        beside.append(&line);
        let controls = column();
        let rows = adw::PreferencesGroup::new();
        controls.append(&rows);
        let places = Rc::new(RefCell::new(Vec::new()));
        let pressed = Rc::new(Cell::new(None));
        let choose = Rc::new(choose);
        let options = onboarding
            .writing
            .iter()
            .map(|place| {
                let check = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
                let row = adw::ActionRow::builder()
                    .title(text(words, place.title))
                    .activatable_widget(&check)
                    .use_markup(false)
                    .build();
                row.add_prefix(&check);
                let id = place.id;
                check.connect_toggled(glib::clone!(
                    #[weak]
                    rows,
                    #[strong]
                    places,
                    #[strong]
                    pressed,
                    #[strong]
                    choose,
                    move |check| {
                        if !rows.is_sensitive() {
                            return;
                        }
                        let mut proposed = places.borrow().clone();
                        proposed.retain(|place| *place != id);
                        if check.is_active() {
                            proposed.push(id);
                        }
                        pressed.set(Some(id));
                        rows.set_sensitive(false);
                        choose(proposed);
                    }
                ));
                rows.add(&row);
                let setup = (!place.setup.is_empty()).then(|| {
                    let group = adw::PreferencesGroup::builder().visible(false).build();
                    for row in &place.setup {
                        if let Control::Integration { app } = &row.control {
                            group.add(&integration_row(*app, row, words, window));
                        }
                    }
                    controls.append(&group);
                    let show = gtk::Button::builder()
                        .label(text(words, onboarding.writing_set_up))
                        .valign(gtk::Align::Center)
                        .visible(false)
                        .build();
                    // Its own words name a button before its Label property does.
                    show.reset_relation(gtk::AccessibleRelation::LabelledBy);
                    show.update_property(&[gtk::accessible::Property::Label(&format!(
                        "{}, {}",
                        text(words, onboarding.writing_set_up),
                        text(words, place.title)
                    ))]);
                    row.add_suffix(&show);
                    (group, show)
                });
                Place {
                    id,
                    check,
                    example: place.example.clone(),
                    line: text(words, place.line),
                    setup,
                }
            })
            .collect();
        let writing = Rc::new(Self {
            beside,
            controls,
            rows,
            places,
            pressed,
            asked: Rc::default(),
            options,
            sentence,
            line,
        });
        for place in &writing.options {
            if let Some((_, show)) = &place.setup {
                let (id, check) = (place.id, place.check.clone());
                show.connect_clicked(glib::clone!(
                    #[weak]
                    writing,
                    move |_| {
                        writing.asked.set(Some(id));
                        // The button leaves, so the keyboard stays on its row.
                        check.grab_focus();
                        writing.show();
                        writing.say();
                    }
                ));
            }
        }
        writing.show();
        writing
    }

    /// The place asked for, the latest one chosen, or the one that needs nothing.
    fn show(&self) {
        let places = self.places.borrow();
        let shown_id = self.asked.get().or(places.last().copied());
        let shown = self
            .options
            .iter()
            .find(|place| Some(place.id) == shown_id)
            .or(self.options.last());
        if let Some(place) = shown {
            self.sentence.show(Some(&place.example));
            self.line.set_label(&place.line);
        }
        for place in &self.options {
            if let Some((setup, show)) = &place.setup {
                let shown = Some(place.id) == shown_id;
                setup.set_visible(shown);
                show.set_visible(!shown && places.contains(&place.id));
            }
        }
    }

    fn say(&self) {
        self.line
            .announce(&self.line.label(), gtk::AccessibleAnnouncementPriority::Low);
    }

    fn finished(&self, saved: Option<Vec<WritingPlace>>) {
        let failed = saved.is_none();
        if let Some(places) = saved {
            self.places.replace(places);
            self.asked.set(None);
        }
        for place in &self.options {
            place.check.set_active(self.places.borrow().contains(&place.id));
        }
        self.show();
        if failed {
            self.line.set_label(&word("settings-choice-failed"));
        }
        self.say();
        self.rows.set_sensitive(true);
        let pressed = self.pressed.take();
        if let Some(place) = self.options.iter().find(|place| Some(place.id) == pressed) {
            place.check.grab_focus();
        }
    }
}

/// Step 4: one switch over the settings that suit most people, and the
/// shortcut that makes the first real citation.
struct Recommended {
    beside: gtk::Box,
    controls: gtk::Box,
    preferences: Vec<(RowId, Rc<PreferenceRow>)>,
    login: Option<gtk::Switch>,
    /// Each row's name and state, in order.
    states: Rc<RefCell<Vec<(RowId, String, RowState)>>>,
    show: Rc<dyn Fn()>,
    cite: gtk::Label,
    cite_words: String,
    cite_unset: String,
    shortcut: adw::ActionRow,
    configure_shortcut: gtk::Button,
}

impl Recommended {
    fn new(
        window: &adw::Window,
        onboarding: &Onboarding,
        words: &Words,
        select: Rc<dyn Fn(Preference, PreferenceValue)>,
        recommend: impl Fn(bool, bool) + 'static,
    ) -> Self {
        let declared = &onboarding.recommended;
        let controls = column();
        let all = adw::SwitchRow::builder()
            .title(text(words, declared.title))
            .use_markup(false)
            .build();
        let states: Vec<_> = declared
            .rows
            .iter()
            .map(|row| (row.id, text(words, row.label), RowState::Off))
            .collect();
        let states = Rc::new(RefCell::new(states));
        // Showing the rows' state must not send it back.
        let showing = Rc::new(Cell::new(false));
        let show: Rc<dyn Fn()> = Rc::new(glib::clone!(
            #[weak]
            all,
            #[strong]
            states,
            #[strong]
            showing,
            #[strong(rename_to = all_on)]
            text(words, declared.all_on),
            #[strong(rename_to = except)]
            text(words, declared.except),
            #[strong(rename_to = turns_on)]
            text(words, declared.turns_on),
            move || {
                let named = |state| {
                    let states = states.borrow();
                    let names = states.iter().filter(|(.., now)| *now == state);
                    names.map(|(_, name, _)| name.as_str()).collect::<Vec<_>>().join(", ")
                };
                let (off, refused) = (named(RowState::Off), named(RowState::Refused));
                showing.set(true);
                all.set_active(off.is_empty());
                showing.set(false);
                all.set_subtitle(&if !off.is_empty() {
                    turns_on.replace("{IBIS_VALUE}", &off)
                } else if !refused.is_empty() {
                    except.replace("{IBIS_VALUE}", &refused)
                } else {
                    all_on.clone()
                });
            }
        ));
        let group = adw::PreferencesGroup::new();
        group.add(&all);
        controls.append(&group);
        let group = adw::PreferencesGroup::new();
        let mut preferences = Vec::new();
        let mut login = None;
        for row in &declared.rows {
            if matches!(row.binding, Binding::Native { key: Native::LoginItem }) {
                let shown = login::row(
                    row,
                    words,
                    window,
                    Rc::new(glib::clone!(
                        #[strong]
                        states,
                        #[strong]
                        show,
                        #[strong(rename_to = id)]
                        row.id,
                        move |on, refused| {
                            let off = if refused { RowState::Refused } else { RowState::Off };
                            set_state(&states, id, if on { RowState::On } else { off });
                            show();
                        }
                    )),
                );
                login = shown.activatable_widget().and_downcast::<gtk::Switch>();
                group.add(&shown);
            } else if let Some(preference) = PreferenceRow::new(row, words, Rc::clone(&select)) {
                group.add(&preference.row);
                preferences.push((row.id, preference));
            }
        }
        controls.append(&group);
        all.connect_active_notify(glib::clone!(
            #[strong]
            login,
            move |all| {
                if !showing.get() {
                    recommend(all.is_active(), login.as_ref().is_some_and(gtk::Switch::state));
                }
            }
        ));

        let beside = column();
        let cite = label("");
        cite.add_css_class("heading");
        beside.append(&cite);
        let hyprland = Compositor::current() == Compositor::Hyprland;
        let shortcut = if hyprland {
            opening_shortcut(&onboarding.shortcut, words)
        } else {
            action_row(&onboarding.shortcut, words)
        };
        // The desktop asks its own question only after this button.
        let configure_shortcut = gtk::Button::builder()
            .label(text(words, "shortcuts-configure"))
            .valign(gtk::Align::Center)
            .action_name("app.welcome-shortcut")
            .visible(!hyprland)
            .build();
        if !hyprland {
            shortcut.add_suffix(&configure_shortcut);
        }
        let group = adw::PreferencesGroup::new();
        group.add(&shortcut);
        beside.append(&group);
        beside.append(&dim(&text(words, onboarding.home)));
        Self {
            beside,
            controls,
            preferences,
            login,
            states,
            show,
            cite,
            cite_words: text(words, onboarding.cite),
            cite_unset: text(words, onboarding.cite_unset),
            shortcut,
            configure_shortcut,
        }
    }

    fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        show_shortcut(&self.shortcut, shortcut.or(status));
        self.configure_shortcut
            .set_visible(shortcut.is_none() && Compositor::current() != Compositor::Hyprland);
        self.cite.set_label(&shortcut.map_or_else(
            || self.cite_unset.clone(),
            |keys| self.cite_words.replace("{IBIS_VALUE}", keys),
        ));
    }

    fn saved(&self, state: &SettingsResult) {
        for (row, preference) in &self.preferences {
            let value = state.preferences.value(preference.key);
            preference.confirm(&value);
            set_state(
                &self.states,
                *row,
                RowState::from(matches!(value, PreferenceValue::Switch(true))),
            );
        }
        // The desktop holds Open at Login, so the switch's answer goes there.
        if let (Some(on), Some(login)) = (state.recommended_login, &self.login)
            && login.state() != on
        {
            set_state(&self.states, RowId::LoginItem, RowState::from(on));
            login.set_active(on);
        }
        (self.show)();
    }

    fn rejected(&self) {
        for (_, preference) in &self.preferences {
            preference.reject();
        }
        (self.show)();
    }
}

/// `Refused` is off because the desktop said no, so Recommended cannot turn it on.
#[derive(Clone, Copy, PartialEq)]
enum RowState {
    On,
    Off,
    Refused,
}

impl From<bool> for RowState {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

fn set_state(states: &RefCell<Vec<(RowId, String, RowState)>>, id: RowId, now: RowState) {
    if let Some(state) = states.borrow_mut().iter_mut().find(|(row, ..)| *row == id) {
        state.2 = now;
    }
}

/// A length that grows with the person's text size, so larger text still fits
/// its step. The desktop keeps the window on the screen.
fn in_text(length: u32) -> i32 {
    adw::LengthUnit::Sp.to_px(f64::from(length), gtk::Settings::default().as_ref()) as i32
}

fn current(pages: &adw::Carousel) -> usize {
    pages.position().round() as usize
}

fn column() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .valign(gtk::Align::Center)
        .build()
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).wrap(true).xalign(0.0).build()
}

fn keycap(keys: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(keys)
        .valign(gtk::Align::Center)
        .css_classes(["ibis-keycap"])
        .build()
}

fn page(
    stacked: &adw::Breakpoint,
    hero: &gtk::Widget,
    heading: &gtk::Widget,
    beside: &gtk::Box,
    controls: &gtk::Box,
) -> gtk::Widget {
    let left = column();
    left.set_valign(gtk::Align::Start);
    hero.set_halign(gtk::Align::Start);
    left.append(hero);
    left.append(heading);
    beside.set_margin_top(design::GAP_RELATED);
    left.append(beside);
    // The clamp counts in text sizes, so the words keep their line length.
    let left = adw::Clamp::builder()
        .maximum_size(LEFT)
        .tightening_threshold(LEFT)
        .child(&left)
        .build();
    left.set_width_request(LEFT);
    // Both sides start at the top, so the title stays on Continue and a control
    // stays under the pointer when choosing it shows more below.
    left.set_valign(gtk::Align::Start);
    controls.set_valign(gtk::Align::Start);
    stacked.add_setter(&left, "maximum-size", Some(&i32::MAX.to_value()));
    stacked.add_setter(hero, "visible", Some(&false.to_value()));
    left.set_hexpand(false);
    controls.set_hexpand(true);
    let columns = gtk::Box::builder()
        .spacing(design::GAP_PAGE)
        .valign(gtk::Align::Start)
        .margin_top(design::GAP_PAGE)
        .margin_bottom(design::GAP_GROUP)
        .margin_start(design::GAP_PAGE)
        .margin_end(design::GAP_PAGE)
        .build();
    columns.append(&left);
    columns.append(controls);
    stacked.add_setter(&columns, "orientation", Some(&gtk::Orientation::Vertical.to_value()));
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .child(&columns)
        .build()
        .upcast()
}

fn heading(title: &str, line: &str) -> gtk::Box {
    let title = gtk::Label::builder()
        .label(title)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["title-1"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .build();
    let heading = column();
    heading.set_valign(gtk::Align::Start);
    heading.append(&title);
    heading.append(&dim(line));
    heading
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
    let image = symbol_small(name);
    image.set_pixel_size(WELCOME_MARK as i32);
    image.add_css_class("accent");
    image.upcast()
}

/// The bird without a tile, as docs/design/foundations.md keeps it for Welcome.
fn bird() -> gtk::Widget {
    let image = symbol_small(crate::icons::SYMBOLIC_NAME);
    image.set_pixel_size(WELCOME_MARK as i32);
    image.add_css_class("ibis-mark");
    image.upcast()
}

pub(super) fn symbol_small(name: &str) -> gtk::Image {
    gtk::Image::builder()
        .icon_name(name)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
}
