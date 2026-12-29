//! The engine owns the introduction. This window keeps its session across
//! Escape, presents one page and a fixed bar, and runs the effects it requests.
mod opening;
mod paper;
mod sources;

use super::*;
use crate::layout_tokens::{WELCOME_HEIGHT, WELCOME_MARK, WELCOME_WIDTH};
use ibis_core::contract::picker::{PickerPracticeOpenRequest, PickerPracticePaper};
use ibis_core::contract::settings::{
    OnboardingMomentId as Moment, OnboardingPlaceId as Place, PracticeProgress, SettingsChangeRequest,
    WelcomeAction as Action, WelcomeEffect, WelcomeRequest, WelcomeState,
};
use ibis_engine::settings::declaration::{OnboardingMoment, OnboardingPlace};
use ibis_engine::settings::welcome::step;

pub struct Welcome {
    window: adw::Window,
    declaration: Rc<Declaration>,
    state: RefCell<Option<WelcomeState>>,
    scroll: gtk::ScrolledWindow,
    title: gtk::Label,
    line: gtk::Label,
    sheet: adw::Clamp,
    error: gtk::Label,
    bar: adw::WrapBox,
    dock: gtk::Grid,
    back: gtk::Button,
    skip: gtk::Button,
    instruction: gtk::Label,
    next: gtk::Button,
    styles: gtk::DropDown,
    sources: sources::Sources,
    ready: adw::PreferencesGroup,
    setup: Vec<(Place, adw::ActionRow)>,
    shortcut: adw::ActionRow,
    configure: gtk::Button,
    keys: RefCell<Option<String>>,
    access: Option<PasteAccess>,
    scene: Cell<usize>,
    timer: RefCell<Option<glib::SourceId>>,
    papers: RefCell<BTreeMap<String, PickerPracticePaper>>,
    revision: Cell<u64>,
    practice: Box<dyn Fn()>,
    save: Box<dyn Fn(SettingsChangeRequest)>,
    saving: Cell<bool>,
}

impl Welcome {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: Rc<Declaration>,
        select: impl Fn(LibraryChoice) + 'static,
        practice: impl Fn() + 'static,
        save: impl Fn(SettingsChangeRequest) + 'static,
        allow: AllowPaste,
    ) -> Rc<Self> {
        let spec = &declaration.onboarding;
        let words = &declaration.words;
        let window = adw::Window::builder()
            .title(&words[spec.title])
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .width_request(360)
            .height_request(320)
            .default_width(WELCOME_WIDTH as i32)
            .default_height(WELCOME_HEIGHT as i32)
            .build();
        window.set_application(parent.application().as_ref());
        crate::keys::close_on_escape(&window);

        let title = gtk::Label::builder()
            .wrap(true)
            .justify(gtk::Justification::Center)
            .accessible_role(gtk::AccessibleRole::Heading)
            .css_classes(["title-1"])
            .build();
        let line = label("");
        line.set_xalign(0.5);
        line.set_justify(gtk::Justification::Center);
        let error = label("");
        error.set_visible(false);
        error.add_css_class("error");
        let sheet = adw::Clamp::builder().maximum_size(620).build();
        let sources = sources::Sources::new(&words[spec.more_sources], select);
        let ready = adw::PreferencesGroup::new();
        let mut access = None;
        let mut shortcut = None;
        let configure = gtk::Button::builder()
            .label(&words["shortcuts-configure"])
            .valign(gtk::Align::Center)
            .action_name("app.welcome-shortcut")
            .build();
        for row in &spec.ready {
            match (&row.control, &row.binding) {
                (Control::Shortcut { .. }, _) => {
                    let shown = opening_shortcut(row, words);
                    if Compositor::current() != Compositor::Hyprland {
                        shown.add_suffix(&configure);
                    }
                    ready.add(&shown);
                    shortcut = Some(shown);
                }
                (
                    _,
                    Binding::Native {
                        key: Native::PasteAccess,
                    },
                ) => {
                    let paste = PasteAccess::new(row, words, &window, allow.clone());
                    ready.add(&paste.row);
                    access = Some(paste);
                }
                (_, Binding::Native { key: Native::LoginItem }) => {
                    ready.add(&login::row(row, words, &window, Rc::new(|_, _| {})))
                }
                _ => unreachable!("unhandled Ready row"),
            }
        }
        let mut setup = Vec::new();
        for place in &spec.places {
            for row in &place.setup {
                if let Control::Integration { app } = &row.control {
                    let shown = integration_row(*app, row, words, &window);
                    shown.set_visible(false);
                    ready.add(&shown);
                    setup.push((place.id, shown));
                }
            }
        }

        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_SECTION)
            .margin_top(design::GAP_GROUP)
            .margin_bottom(design::GAP_PAGE)
            .margin_start(design::GAP_SECTION)
            .margin_end(design::GAP_SECTION)
            .valign(gtk::Align::Center)
            .build();
        body.append(&title);
        body.append(&line);
        body.append(&sheet);
        body.append(&sources.group);
        body.append(&ready);
        body.append(&error);
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&adw::Clamp::builder().maximum_size(660).child(&body).build())
            .vexpand(true)
            .build();

        let back = gtk::Button::builder()
            .icon_name("go-previous-symbolic")
            .tooltip_text(&words[spec.back])
            .build();
        back.update_property(&[gtk::accessible::Property::Label(&words[spec.back])]);
        let skip = gtk::Button::builder()
            .label(&words[spec.opening.skip])
            .css_classes(["flat"])
            .build();
        let next = gtk::Button::new();
        let styles = gtk::DropDown::from_strings(&[]);
        let instruction = label("");
        instruction.set_hexpand(true);
        instruction.set_xalign(0.5);
        instruction.set_justify(gtk::Justification::Center);
        let bar = wrap();
        // Name the group so Orca can give the question once on entry.
        let dock = gtk::Grid::builder()
            .accessible_role(gtk::AccessibleRole::Group)
            .column_spacing(design::GAP_RELATED)
            .row_spacing(design::GAP_RELATED)
            .build();
        dock.update_property(&[gtk::accessible::Property::Label(&words[spec.opening.question])]);
        bar.append(&dock);
        bar.append(&back);
        bar.append(&styles);
        bar.append(&instruction);
        bar.append(&skip);
        bar.append(&next);
        bar.add_css_class("ibis-welcome-bar");
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&scroll));
        toolbar.add_bottom_bar(&bar);
        toolbar.set_bottom_bar_style(adw::ToolbarStyle::Raised);
        window.set_content(Some(&toolbar));

        // Keep the bar, type and keyboard focus in place. The short page
        // drops decorative lines and the dock keeps the names of the apps.
        use adw::BreakpointConditionLengthType::{MaxHeight, MaxWidth};
        let compact = |dimension, length| {
            let condition = adw::BreakpointCondition::new_length(dimension, length, adw::LengthUnit::Sp);
            let point = adw::Breakpoint::new(condition);
            for property in ["spacing", "margin-top", "margin-bottom"] {
                point.add_setter(&body, property, Some(&design::GAP_RELATED.to_value()));
            }
            point
        };
        let short = compact(MaxHeight, 440.0);
        let medium = compact(MaxWidth, 560.0);
        let narrow = compact(MaxWidth, 340.0);
        window.connect_current_breakpoint_notify(glib::clone!(
            #[weak]
            title,
            move |window| {
                if window.current_breakpoint().is_some() {
                    window.add_css_class("ibis-welcome-compact");
                    title.set_css_classes(&["title-3"]);
                } else {
                    window.remove_css_class("ibis-welcome-compact");
                    title.set_css_classes(&["title-1"]);
                }
            }
        ));

        let view = Rc::new(Self {
            window,
            declaration,
            scroll,
            title,
            line,
            sheet,
            error,
            bar,
            dock,
            back,
            skip,
            instruction,
            next,
            styles,
            sources,
            ready,
            setup,
            shortcut: shortcut.expect("the opening shortcut"),
            configure,
            access,
            state: RefCell::default(),
            keys: RefCell::default(),
            scene: Cell::default(),
            timer: RefCell::default(),
            papers: RefCell::default(),
            revision: Cell::default(),
            saving: Cell::default(),
            practice: Box::new(practice),
            save: Box::new(save),
        });
        view.build_dock(&medium, &narrow);
        // The last matching breakpoint wins. A short window can still fit a single row.
        view.window.add_breakpoint(short);
        view.window.add_breakpoint(medium);
        view.window.add_breakpoint(narrow);
        view.window.connect_hide(glib::clone!(
            #[weak]
            view,
            move |_| view.pause()
        ));
        view.back.connect_clicked(glib::clone!(
            #[weak]
            view,
            move |_| view.act(Action::Back)
        ));
        view.skip.connect_clicked(glib::clone!(
            #[weak]
            view,
            move |_| view.act(Action::Skip)
        ));
        view.next.connect_clicked(glib::clone!(
            #[weak]
            view,
            move |_| view.act(Action::Next)
        ));
        view.styles.connect_selected_notify(glib::clone!(
            #[weak]
            view,
            move |styles| {
                let output = {
                    let Ok(state) = view.state.try_borrow() else { return };
                    let Some(state) = state.as_ref().filter(|state| state.moment == Moment::Style) else {
                        return;
                    };
                    let Some(style) = view.place(state).styles.get(styles.selected() as usize) else {
                        return;
                    };
                    if style.output == state.output {
                        return;
                    }
                    style.output.to_owned()
                };
                view.act(Action::Style { output });
            }
        ));
        view
    }

    fn wide_only(&self, widget: &impl IsA<gtk::Widget>) {
        self.window
            .bind_property("current-breakpoint", widget, "visible")
            .transform_to(|_, compact: Option<adw::Breakpoint>| Some(compact.is_none()))
            .sync_create()
            .build();
    }

    fn text(&self, id: &str) -> &str {
        &self.declaration.words[id]
    }

    fn place(&self, state: &WelcomeState) -> &OnboardingPlace {
        self.declaration
            .onboarding
            .places
            .iter()
            .find(|place| Some(place.id) == state.place)
            .expect("chosen place")
    }

    fn moment(&self, state: &WelcomeState) -> &OnboardingMoment {
        self.declaration
            .onboarding
            .moments
            .iter()
            .find(|m| m.id == state.moment)
            .expect("declared moment")
    }

    pub fn present(self: &Rc<Self>, shortcut: Option<&str>, status: Option<&str>) {
        self.set_shortcut(shortcut, status);
        if !self.is_visible() {
            self.sources.refresh();
            if self.state.borrow().is_none() {
                self.ready.set_visible(false);
                self.sources.group.set_visible(false);
                self.bar.set_visible(false);
            }
        }
        self.window.present();
        self.play();
    }

    pub fn window(&self) -> &adw::Window {
        &self.window
    }
    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    fn act(self: &Rc<Self>, action: Action) {
        if self.saving.get() || self.sources.pending.get() {
            return;
        }
        let reformat = matches!(action, Action::Choose { .. } | Action::Land { .. });
        let change_style = matches!(action, Action::Style { .. });
        let progress = matches!(action, Action::Opened | Action::Typed | Action::CancelPractice);
        let result = step(WelcomeRequest {
            action,
            state: self.state.take(),
        });
        let state = &result.state;
        if reformat {
            self.format(state, self.place(state));
        }
        if progress {
            self.controls(state);
        } else if change_style {
            self.show_paper(state);
        } else if result.effect == WelcomeEffect::None {
            self.render(state);
        }
        let effect = result.effect;
        self.state.replace(Some(result.state));
        match effect {
            WelcomeEffect::None => {}
            WelcomeEffect::Practice => (self.practice)(),
            WelcomeEffect::Close => self.finished(),
            WelcomeEffect::Finish => {
                let change = {
                    let state = self.state.borrow();
                    let state = state.as_ref().unwrap();
                    SettingsChangeRequest::FinishWelcome {
                        place: self.place(state).writing,
                        practiced: state.practiced,
                    }
                };
                self.saving.set(true);
                self.bar.set_sensitive(false);
                self.ready.set_sensitive(false);
                (self.save)(change);
            }
        }
    }

    fn render(self: &Rc<Self>, state: &WelcomeState) {
        self.pause();
        self.scroll.vadjustment().set_value(0.0);
        self.bar.set_visible(true);
        self.sheet
            .set_visible(state.opening || matches!(state.moment, Moment::Cite | Moment::Page | Moment::Style));
        self.sources
            .group
            .set_visible(!state.opening && state.moment == Moment::Library);
        if state.moment != Moment::Ready {
            self.ready.set_visible(false);
        }
        self.dock.set_visible(state.question);
        self.back.set_visible(!state.opening);
        self.styles.set_visible(!state.opening && state.moment == Moment::Style);
        self.next.set_visible(!state.opening);
        self.instruction.set_visible(!state.opening);
        self.line.set_visible(false);
        self.error.set_visible(false);
        if state.opening {
            self.opening(state);
            return;
        }
        let moment = self.moment(state);
        let place = self.place(state);
        let title = self.text(moment.title);
        self.title.set_text(title);
        self.next
            .update_property(&[gtk::accessible::Property::Description(title)]);
        let mut line = moment.line.map(|id| self.text(id)).unwrap_or_default().to_owned();
        if state.moment == Moment::Ready {
            line.push('\n');
            line.push_str(self.text(place.line));
            for (id, row) in &self.setup {
                row.set_visible(*id == place.id);
            }
            self.ready.set_visible(true);
        }
        self.line.set_text(&line);
        self.line.set_visible(!line.is_empty());
        if state.moment == Moment::Style {
            let labels: Vec<_> = place.styles.iter().map(|style| self.text(style.title)).collect();
            self.styles.set_model(Some(&gtk::StringList::new(&labels)));
            self.styles.set_selected(
                place
                    .styles
                    .iter()
                    .position(|style| style.output == state.output)
                    .unwrap_or(0) as u32,
            );
            self.styles.update_property(&[gtk::accessible::Property::Label(title)]);
        }
        if self.sheet.is_visible() {
            self.show_paper(state);
        }
        self.controls(state);
        self.window.set_default_widget(Some(&self.next));
        self.next.grab_focus();
    }

    fn controls(&self, state: &WelcomeState) {
        let moment = self.moment(state);
        let later = state.moment == Moment::Library && !self.sources.selected.get();
        let landed = moment.landed.as_ref().filter(|_| state.landed);
        self.skip
            .set_visible(state.instruction.is_some() && moment.skip.is_some());
        if let Some(skip) = moment.skip {
            self.skip.set_label(self.text(skip));
        }
        self.next.set_label(self.text(if later {
            moment.skip.unwrap_or(moment.next)
        } else {
            landed.map_or(moment.next, |done| done.next)
        }));
        if later {
            self.next.remove_css_class("suggested-action");
        } else {
            self.next.add_css_class("suggested-action");
        }
        let words = self
            .prompt(state)
            .or_else(|| landed.and_then(|done| done.line).map(|id| self.text(id).to_owned()));
        self.instruction.set_text(&words.unwrap_or_default());
    }

    fn prompt(&self, state: &WelcomeState) -> Option<String> {
        let event = state.instruction?;
        let hint = self
            .moment(state)
            .instructions
            .iter()
            .find(|hint| hint.event == event)?;
        let keys = self.keys.borrow();
        Some(match hint.key.as_deref().or(keys.as_deref()) {
            Some(key) => self.text(hint.title).replace("{IBIS_VALUE}", key),
            None => self.text(hint.without_shortcut.unwrap_or(hint.title)).to_owned(),
        })
    }

    pub fn waiting_for_shortcut(&self) -> bool {
        self.is_visible() && self.state.borrow().as_ref().is_some_and(|s| s.instruction.is_some())
    }

    pub fn practice_request(&self) -> Option<PickerPracticeOpenRequest> {
        if !self.waiting_for_shortcut() {
            return None;
        }
        let state = self.state.borrow();
        let state = state.as_ref()?;
        let words = self
            .moment(state)
            .instructions
            .iter()
            .find(|i| i.event == PracticeProgress::Typed)?
            .key
            .clone();
        // A delayed open must not follow Skip or Back into another moment.
        self.bar.set_sensitive(false);
        Some(PickerPracticeOpenRequest {
            language: catalogue::language(),
            words,
            output: Some(state.output.clone()),
        })
    }

    pub fn practice_hint(self: &Rc<Self>, typed: bool) -> Option<String> {
        if !self.waiting_for_shortcut() {
            return None;
        }
        let (next, action) = if typed {
            (PracticeProgress::Submitted, Action::Typed)
        } else {
            (PracticeProgress::Typed, Action::Opened)
        };
        if self.state.borrow().as_ref()?.instruction != Some(next) {
            self.act(action);
        }
        self.prompt(self.state.borrow().as_ref()?)
    }

    pub fn use_library(self: &Rc<Self>) {
        self.act(Action::Skip);
    }

    pub fn cancel_practice(self: &Rc<Self>) {
        self.bar.set_sensitive(true);
        if self.state.borrow().as_ref().is_some_and(|s| s.instruction.is_some()) {
            self.act(Action::CancelPractice);
        }
        self.next.grab_focus();
    }

    pub fn practice_landed(self: &Rc<Self>, text: String, items: Vec<ibis_core::contract::CitationItem>) {
        self.bar.set_sensitive(true);
        self.act(Action::Land {
            text: text.clone(),
            items,
        });
        let state = self.state.borrow();
        if let Some(state) = state.as_ref().filter(|s| s.landed)
            && let Some(id) = self.moment(state).sentence
        {
            self.title.announce(
                &self.text(id).replace("{IBIS_VALUE}", &text),
                gtk::AccessibleAnnouncementPriority::Medium,
            );
        }
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        show_shortcut(&self.shortcut, shortcut.or(status));
        self.configure
            .set_visible(shortcut.is_none() && Compositor::current() != Compositor::Hyprland);
        self.keys.replace(shortcut.map(str::to_owned));
        if let Some(state) = self.state.borrow().as_ref().filter(|s| s.instruction.is_some()) {
            self.controls(state);
        }
    }

    pub fn paste_access(&self, enabled: bool, ready: bool) {
        if let Some(access) = &self.access {
            access.update(enabled, ready);
            if !enabled {
                access.row.set_visible(true);
                access.button.set_visible(false);
                access.row.set_subtitle(self.text("picker-native-paste-copy-mode"));
            }
        }
    }

    pub fn saved(self: &Rc<Self>, state: &SettingsResult) {
        self.sources.saved(self, state);
        if !self.saving.get() && self.sources.group.is_visible() {
            self.bar.set_sensitive(true);
        }
        if !self.is_visible() {
            return;
        }
        if self.state.borrow().is_none() {
            self.act(Action::Start {
                first_run: state.first_run,
                question: self.skip_opening(),
            });
        } else if let Some(state) = self.state.borrow().as_ref().filter(|s| s.moment == Moment::Library) {
            self.controls(state);
        }
    }

    pub fn finish_reply(&self, result: Result<(), &str>) {
        self.saving.set(false);
        self.bar.set_sensitive(true);
        self.ready.set_sensitive(true);
        match result {
            Ok(()) => self.finished(),
            Err(error) => self.problem(error),
        }
    }

    fn finished(&self) {
        self.window.close();
        self.state.take();
        self.scene.set(0);
        self.revision.set(self.revision.get() + 1);
        self.papers.borrow_mut().clear();
    }

    pub fn reject_library(&self, text: &str) {
        self.sources.complete();
        self.bar.set_sensitive(true);
        self.problem(text);
    }

    fn problem(&self, text: &str) {
        self.error.set_text(text);
        self.error.set_visible(true);
        self.error.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
    }

    pub fn unavailable(&self) {
        self.saving.set(false);
        self.ready.set_sensitive(true);
        self.reject_library(&word("settings-read-failed"));
    }
}

fn wrap() -> adw::WrapBox {
    adw::WrapBox::builder()
        .align(0.5)
        .child_spacing(design::GAP_RELATED)
        .line_spacing(design::GAP_RELATED)
        .build()
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .build()
}

pub(super) fn symbol_small(name: &str) -> gtk::Image {
    gtk::Image::builder()
        .icon_name(name)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
}
