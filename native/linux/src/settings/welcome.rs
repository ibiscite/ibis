mod sources;

use super::*;
use crate::layout_tokens::{WELCOME_HEIGHT, WELCOME_WIDTH};
use ibis_engine::settings::declaration::{OnboardingStep, PracticeProgress};
use sources::Sources;

#[derive(Default)]
struct Setup {
    practice: bool,
    progress: Vec<PracticeProgress>,
    landed: Option<String>,
}

impl Setup {
    fn record(&mut self, event: PracticeProgress) -> bool {
        if event == PracticeProgress::Opened {
            self.progress.clear();
            self.landed = None;
        }
        if self.progress.contains(&event) {
            return false;
        }
        self.progress.push(event);
        true
    }
}

pub enum WelcomeAction {
    Practice,
    Editors(PageId),
    Finish,
}

pub struct Welcome {
    window: adw::Window,
    declaration: Rc<Declaration>,
    setup: RefCell<Setup>,
    navigation: adw::NavigationView,
    library: adw::NavigationPage,
    practice: adw::NavigationPage,
    sources: Sources,
    heading: gtk::Stack,
    paper: gtk::Stack,
    sentence: gtk::Label,
    hints: gtk::Stack,
    ticks: Vec<gtk::Stack>,
    opening: gtk::Label,
    moves: Vec<adw::ShortcutLabel>,
    shortcut: adw::ActionRow,
    back: gtk::Button,
    other: gtk::Button,
    next: gtk::Button,
}

type Words = BTreeMap<&'static str, String>;

fn text(words: &Words, id: &str) -> String {
    words.get(id).cloned().unwrap_or_else(|| word(id))
}

impl Welcome {
    pub fn new(
        parent: &adw::ApplicationWindow,
        declaration: &Rc<Declaration>,
        select: impl Fn(LibraryChoice) + 'static,
        action: impl Fn(WelcomeAction) + 'static,
    ) -> Rc<Self> {
        let spec = &declaration.onboarding;
        let words = &declaration.words;
        let window = adw::Window::builder()
            .title(text(words, spec.title))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .default_width(in_text(WELCOME_WIDTH))
            .default_height(in_text(WELCOME_HEIGHT))
            .build();
        window.set_application(parent.application().as_ref());
        crate::keys::close_on_escape(&window);

        let bird = symbol_small(crate::icons::SYMBOLIC_NAME);
        bird.set_pixel_size(spec.bird_size as i32);
        bird.set_margin_top(design::GAP_GROUP);
        bird.add_css_class("ibis-mark");
        let navigation = adw::NavigationView::builder()
            .pop_on_escape(false)
            .vexpand(true)
            .build();
        let page = |step: &OnboardingStep, content: &gtk::Box| {
            let clamp = adw::Clamp::builder()
                .maximum_size(spec.column_width as i32)
                .tightening_threshold(spec.column_width as i32)
                .margin_start(design::GAP_GROUP)
                .margin_end(design::GAP_GROUP)
                .child(content)
                .build();
            let scroll = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&clamp)
                .build();
            adw::NavigationPage::new(&scroll, &text(words, step.title))
        };
        let sources = Sources::new(&window, declaration, Rc::new(select));
        let first = column();
        first.append(&heading(words, &spec.pages[0]));
        first.append(&sources.group);
        let library = page(&spec.pages[0], &first);

        let second = column();
        let heading = pair(&heading(words, &spec.pages[1]), &heading(words, &spec.landed));
        second.append(&heading);
        let template = text(words, spec.try_sentence);
        let prefix = template
            .split("{IBIS_VALUE}")
            .next()
            .unwrap_or_default()
            .trim_end_matches([' ', '\u{2068}']);
        let draft = paper_label();
        draft.update_property(&[gtk::accessible::Property::Label(prefix)]);
        ink(&draft, &format!("{prefix}│"), prefix.len(), "│".len());
        let sentence = paper_label();
        let paper = pair(&draft, &sentence);
        paper.add_css_class("card");
        paper.set_transition_type(gtk::StackTransitionType::Crossfade);
        second.append(&paper);

        let instructions = columns();
        let opening = keycap("");
        let mut ticks = Vec::new();
        for (index, item) in spec.instructions.iter().enumerate() {
            let tick = symbol_small("object-select-symbolic");
            tick.add_css_class("accent");
            let mark = pair(&gtk::Label::new(Some(&(index + 1).to_string())), &tick);
            let row = hint(words, item.title, gtk::Orientation::Horizontal);
            row.prepend(&mark);
            match item.key.as_deref() {
                None => row.append(&opening),
                Some(key) if item.event == PracticeProgress::Submitted => {
                    let enter = adw::ShortcutLabel::new("Return");
                    enter
                        .upcast_ref::<gtk::Widget>()
                        .update_property(&[gtk::accessible::Property::Label(key)]);
                    row.append(&enter);
                }
                Some(key) => row.append(&keycap(key)),
            }
            instructions.append(&row);
            ticks.push(mark);
        }
        let tips = columns();
        let mut moves = Vec::new();
        for tip in &spec.next_moves {
            let row = hint(words, tip.title, gtk::Orientation::Vertical);
            let key = adw::ShortcutLabel::new("");
            key.set_halign(gtk::Align::Center);
            key.set_disabled_text(tip.keys.as_deref().unwrap_or_default());
            row.prepend(&key);
            tips.append(&row);
            moves.push(key);
        }
        let hints = pair(&instructions, &tips);
        second.append(&hints);

        let settings = adw::PreferencesGroup::builder()
            .title(text(words, spec.before_writing))
            .build();
        let shortcut = if Compositor::current() == Compositor::Hyprland {
            opening_shortcut(&spec.shortcut, words)
        } else {
            let row = action_row(&spec.shortcut, words);
            let configure = gtk::Button::builder()
                .label(text(words, "shortcuts-configure"))
                .valign(gtk::Align::Center)
                .action_name("app.welcome-shortcut")
                .build();
            // Not the row's own widget: that would give the button the row's name, Open Ibis.
            row.add_suffix(&configure);
            row
        };
        settings.add(&shortcut);
        settings.add(&login::row(&spec.login, words, &window, Rc::new(|_, _| {})));
        let editors = adw::ActionRow::builder()
            .title(text(words, spec.editors_label))
            .activatable(true)
            .build();
        editors.add_suffix(&symbol_small("go-next-symbolic"));
        let action = Rc::new(action);
        let open = action.clone();
        let target = spec.editors_page;
        editors.connect_activated(move |_| open(WelcomeAction::Editors(target)));
        settings.add(&editors);
        second.append(&settings);
        let practice = page(&spec.pages[1], &second);

        let back = gtk::Button::with_label(&text(words, spec.back));
        let button = |primary: bool| {
            let labels = gtk::Stack::new();
            for step in spec.pages.iter().chain([&spec.landed]) {
                let id = if primary { Some(step.next) } else { step.other };
                if let Some(id) = id {
                    labels.add_named(&gtk::Label::new(Some(&text(words, id))), Some(id));
                }
            }
            gtk::Button::builder().child(&labels).build()
        };
        let other = button(false);
        let next = button(true);
        next.add_css_class("suggested-action");
        let bar = gtk::ActionBar::new();
        bar.pack_start(&back);
        bar.pack_end(&next);
        bar.pack_end(&other);
        let toolbar = adw::ToolbarView::new();
        // The bird stands beside the window's buttons, not under an empty bar.
        toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        toolbar.set_extend_content_to_top_edge(true);
        let content = column();
        content.append(&bird);
        content.append(&navigation);
        toolbar.set_content(Some(&content));
        toolbar.add_bottom_bar(&bar);
        window.set_content(Some(&toolbar));
        window.set_default_widget(Some(&next));

        let view = Rc::new(Self {
            window,
            declaration: declaration.clone(),
            setup: RefCell::default(),
            navigation,
            library,
            practice,
            sources,
            heading,
            paper,
            sentence,
            hints,
            ticks,
            opening,
            moves,
            shortcut,
            back,
            other,
            next,
        });
        view.back.connect_clicked(glib::clone!(
            #[weak]
            view,
            move |_| view.go(false)
        ));
        for (button, primary) in [(&view.next, true), (&view.other, false)] {
            button.connect_clicked(glib::clone!(
                #[weak]
                view,
                #[strong]
                action,
                move |_| {
                    let practice = view.setup.borrow().practice;
                    let done = view.setup.borrow().landed.is_some();
                    match (practice, primary) {
                        (false, false) => view.window.close(),
                        (false, true) => view.go(true),
                        (true, _) if primary != done => action(WelcomeAction::Practice),
                        _ => {
                            view.window.close();
                            view.setup.take();
                            view.go(false);
                            action(WelcomeAction::Finish);
                        }
                    }
                }
            ));
        }
        view.go(false);
        view
    }

    fn go(&self, practice: bool) {
        self.setup.borrow_mut().practice = practice;
        self.refresh();
        let page = if practice { &self.practice } else { &self.library };
        self.navigation.replace(std::slice::from_ref(page));
        if let Some(scroll) = page.child().and_downcast::<gtk::ScrolledWindow>() {
            scroll.vadjustment().set_value(0.0);
        }
        self.next.grab_focus();
    }

    fn refresh(&self) {
        let setup = self.setup.borrow();
        let spec = &self.declaration.onboarding;
        let words = &self.declaration.words;
        let done = setup.landed.is_some();
        let step = if !setup.practice {
            &spec.pages[0]
        } else if done {
            &spec.landed
        } else {
            &spec.pages[1]
        };
        self.back.set_visible(setup.practice);
        for (button, id) in [(&self.next, Some(step.next)), (&self.other, step.other)] {
            button.set_visible(id.is_some());
            if let Some(id) = id
                && let Some(labels) = button.child().and_downcast::<gtk::Stack>()
            {
                labels.set_visible_child_name(id);
                button.update_property(&[gtk::accessible::Property::Label(&text(words, id))]);
            }
        }
        for (mark, item) in self.ticks.iter().zip(&spec.instructions) {
            let checked = setup.progress.contains(&item.event);
            show(mark, checked);
            if checked {
                mark.update_property(&[gtk::accessible::Property::Label(&text(words, spec.landed.next))]);
            } else {
                mark.reset_property(gtk::AccessibleProperty::Label);
            }
        }
        show(&self.heading, done);
        show(&self.hints, done);
        if let Some(citation) = &setup.landed {
            let template = text(words, spec.try_sentence);
            let start = template.find("{IBIS_VALUE}").unwrap_or_default();
            ink(
                &self.sentence,
                &template.replace("{IBIS_VALUE}", citation),
                start,
                citation.len(),
            );
        } else {
            self.sentence.set_label("");
        }
        self.paper
            .set_transition_duration(if done && self.window.settings().is_gtk_enable_animations() {
                180
            } else {
                0
            });
        show(&self.paper, done);
    }

    pub fn present(&self, shortcut: Option<&str>, status: Option<&str>) {
        self.set_shortcut(shortcut, status);
        self.window.present();
        self.next.grab_focus();
    }

    pub fn window(&self) -> &adw::Window {
        &self.window
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn waiting_for_shortcut(&self) -> bool {
        self.is_visible() && self.setup.borrow().practice
    }

    pub fn progress(&self, event: PracticeProgress) {
        if self.waiting_for_shortcut() && self.setup.borrow_mut().record(event) {
            self.refresh();
        }
    }

    pub fn practice_landed(&self, citation: &str) -> bool {
        if !self.waiting_for_shortcut() || self.setup.borrow().landed.is_some() {
            return false;
        }
        self.setup.borrow_mut().landed = Some(citation.to_owned());
        self.refresh();
        self.window.present();
        self.next.grab_focus();
        self.sentence
            .announce(&self.sentence.label(), gtk::AccessibleAnnouncementPriority::Medium);
        true
    }

    pub fn set_shortcut(&self, shortcut: Option<&str>, status: Option<&str>) {
        show_shortcut(&self.shortcut, shortcut.or(status));
        let open = text(&self.declaration.words, self.declaration.onboarding.pages[1].next);
        self.opening.set_label(shortcut.unwrap_or(&open));
    }

    pub fn saved(&self, state: &SettingsResult) {
        self.sources.saved(state);
        for (label, tip) in self.moves.iter().zip(&self.declaration.onboarding.next_moves) {
            if let Some(binding) = state.keys.iter().find(|binding| binding.command == tip.command) {
                let key = binding.keys.first().and_then(crate::keys::accelerator);
                label.set_disabled_text(&word("shortcuts-not-assigned"));
                label.set_accelerator(key.as_deref().unwrap_or_default());
            }
        }
    }

    pub fn reject_library(&self, message: &str) {
        self.sources.reject(message);
    }

    pub fn unavailable(&self) {
        self.reject_library(&word("settings-read-failed"));
    }
}

/// A length that grows with the person's text size, so larger text still fits
/// its step. The desktop keeps the window on the screen.
fn in_text(length: u32) -> i32 {
    adw::LengthUnit::Sp.to_px(f64::from(length), gtk::Settings::default().as_ref()) as i32
}

fn column() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT)
}

fn heading(words: &Words, step: &OnboardingStep) -> gtk::Box {
    let title = gtk::Label::builder()
        .label(text(words, step.title))
        .wrap(true)
        .css_classes(["title-1"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .build();
    let line = gtk::Label::builder()
        .label(text(words, step.line))
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(["dim-label", "caption"])
        .build();
    let group = column();
    group.append(&title);
    group.append(&line);
    group
}

fn pair(before: &impl IsA<gtk::Widget>, after: &impl IsA<gtk::Widget>) -> gtk::Stack {
    let stack = gtk::Stack::new();
    stack.add_named(before, Some("before"));
    stack.add_named(after, Some("after"));
    stack
}

fn show(stack: &gtk::Stack, after: bool) {
    stack.set_visible_child_name(if after { "after" } else { "before" });
}

/// Three equal columns, so both pages fit without scrolling.
fn columns() -> gtk::Box {
    gtk::Box::builder()
        .homogeneous(true)
        .spacing(design::GAP_GROUP)
        .valign(gtk::Align::Center)
        .build()
}

fn hint(words: &Words, title: &str, orientation: gtk::Orientation) -> gtk::Box {
    let hint = gtk::Box::builder()
        .orientation(orientation)
        .css_name("shortcut-label")
        .spacing(design::GAP_RELATED)
        .halign(gtk::Align::Center)
        .build();
    let label = gtk::Label::builder()
        .label(text(words, title))
        .wrap(true)
        .justify(gtk::Justification::Center)
        .build();
    hint.append(&label);
    hint
}

fn keycap(key: &str) -> gtk::Label {
    gtk::Label::builder().label(key).css_classes(["keycap"]).build()
}

fn paper_label() -> gtk::Label {
    gtk::Label::builder()
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.0)
        .css_classes(["ibis-sample", "ibis-sentence"])
        .build()
}

fn ink(label: &gtk::Label, words: &str, offset: usize, length: usize) {
    let start = offset as u32;
    let end = start + length as u32;
    let style = adw::StyleManager::default();
    let accent = style.accent_color().to_standalone_rgba(style.is_dark());
    let part = |value: f32| (f64::from(value) * f64::from(u16::MAX)) as u16;
    let mut colour =
        gtk::pango::AttrColor::new_foreground(part(accent.red()), part(accent.green()), part(accent.blue()));
    colour.set_start_index(start);
    colour.set_end_index(end);
    let attributes = gtk::pango::AttrList::new();
    attributes.insert(colour);
    label.set_label(words);
    label.set_attributes(Some(&attributes));
}
pub(super) fn symbol_small(name: &str) -> gtk::Image {
    gtk::Image::builder()
        .icon_name(name)
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submitting_a_sample_without_typing_does_not_tick_typing() {
        use PracticeProgress::*;
        let mut setup = Setup::default();
        setup.record(Opened);
        setup.record(Submitted);
        assert_eq!(setup.progress, [Opened, Submitted]);
        setup.landed = Some("(Example, 2025)".into());
        setup.record(Opened);
        assert!(setup.landed.is_none());
        assert_eq!(setup.progress, [Opened]);
        assert!(setup.record(Typed));
        assert!(!setup.record(Typed));
        assert_eq!(setup.progress, [Opened, Typed]);
    }
}
