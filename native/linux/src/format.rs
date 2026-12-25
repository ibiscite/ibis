use crate::layout_tokens::design;
use adw::prelude::*;
use gtk::{gio, glib};

use crate::engine::action;
use ibis_core::contract::picker::{
    PickerActionId, PickerChangeFormatRequest, PickerFormatMenu, PickerFormatMenuRequest, PickerFormatOption,
    PickerFormatPreviewRequest, PickerFormatPreviewResult, PickerFormatScope, PickerState, PickerWhyFormat,
    PickerWhyFormatRequest,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What choosing in the format menu asks for.
#[derive(Clone)]
pub enum Choice {
    /// This citation only; `None` goes back to the usual format.
    Once(Option<String>),
    /// Remember or forget the format for the app the picker was summoned over.
    Change(PickerChangeFormatRequest),
}

/// A format search uses the header entry while keeping the reference query intact.
type Toggled = Box<dyn Fn(bool, &str)>;
type Select = Box<dyn Fn(Choice)>;

pub struct Selector {
    pub button: gtk::Button,
    button_label: gtk::Label,
    pub page: gtk::Stack,
    pub footer: adw::WrapBox,
    pub menu: gtk::Box,
    toggled: RefCell<Option<Toggled>>,
    read_menu: RefCell<Option<Box<dyn Fn()>>>,
    select: RefCell<Option<Select>>,
    explain: RefCell<Option<Box<dyn Fn()>>>,
    why_label: RefCell<Option<String>>,
    find: gtk::Entry,
    reference_query: RefCell<Option<String>>,
    options_button: gtk::MenuButton,
    remember: gtk::Button,
    use_once: gtk::Button,
    choices: gtk::ListBox,
    no_matches: gtk::Label,
    preview: gtk::Label,
    preview_title: gtk::Label,
    entry_heading: gtk::Label,
    entry: gtk::Label,
    note: gtk::Label,
    restore: RefCell<Option<String>>,
    /// Pointer motion can change the sample, never the choice applied by the footer or Return.
    previewed: RefCell<Option<String>>,
    read_preview: RefCell<Option<Box<dyn Fn()>>>,
    remember_label: RefCell<Option<String>>,
    options: RefCell<Vec<(gtk::ListBoxRow, PickerFormatOption)>>,
    generation: Cell<u64>,
    menu_loaded: Cell<bool>,
    revision: Cell<u64>,
    scope: RefCell<Option<PickerFormatScope>>,
    format: RefCell<Option<String>>,
    held: Cell<bool>,
    remembered_owner: RefCell<Option<String>>,
}

/// The sample for the selected or hovered format.
pub struct Sample {
    citation: String,
    sentence: String,
    entry: Option<(String, String)>,
    hanging_indent: bool,
    note: Option<String>,
}

impl Sample {
    pub fn from_result(result: PickerFormatPreviewResult) -> Option<Self> {
        let markup = |line: &ibis_core::contract::picker::PickerPeekText| {
            crate::picker::rows::display_markup(&line.display, &line.text)
                .unwrap_or_else(|| glib::markup_escape_text(&line.text).to_string())
        };
        let citation = result.citation?;
        let cited = markup(&citation);
        let mut note = None;
        let sentence = if let Some(sample) = &result.sample {
            let before = glib::markup_escape_text(&sample.before);
            let after = glib::markup_escape_text(&sample.after);
            if let Some(mark) = &sample.note_mark {
                let mark = glib::markup_escape_text(mark);
                note = Some(format!("{mark} {cited}"));
                format!("{before}<sup>{mark}</sup>{after}")
            } else {
                format!("{before} {cited}{after}")
            }
        } else if citation.label.is_empty() {
            cited
        } else {
            format!("{}\n{cited}", glib::markup_escape_text(&citation.label))
        };
        let entry = result.entry.map(|entry| {
            let body = markup(&entry);
            let heading = result.sample.as_ref().and_then(|sample| sample.heading.clone());
            (heading.unwrap_or(entry.label), body)
        });
        Some(Self {
            citation: citation.text,
            sentence,
            entry,
            hanging_indent: result.sample.is_some_and(|sample| sample.hanging_indent),
            note,
        })
    }
}

impl Selector {
    pub fn new(find: &gtk::Entry) -> Rc<Self> {
        let button_label = gtk::Label::new(Some(&crate::word("picker-native-format")));
        button_label.set_wrap(true);
        button_label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        let face = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        face.append(&button_label);
        face.append(&gtk::Image::from_icon_name("pan-up-symbolic"));
        // This replaces the results in place. GtkMenuButton requires a popup and owns its focus.
        let button = gtk::Button::builder().child(&face).sensitive(false).build();
        let back = gtk::Button::with_label(&crate::word("picker-format-back-to-references"));
        let options_button = gtk::MenuButton::builder()
            .label(crate::word("picker-format-options"))
            .sensitive(false)
            .build();
        let remember = gtk::Button::builder().visible(false).build();
        let use_once = gtk::Button::builder()
            .label(crate::word("picker-why-use-once"))
            .sensitive(false)
            .css_classes(["suggested-action"])
            .build();
        let footer = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .css_classes(["ibis-action-row"])
            .visible(false)
            .build();
        for control in [
            back.upcast_ref::<gtk::Widget>(),
            options_button.upcast_ref(),
            remember.upcast_ref(),
            use_once.upcast_ref(),
        ] {
            control.set_valign(gtk::Align::Center);
        }
        footer.append(&back);
        footer.append(&options_button);
        footer.append(&gtk::Box::builder().hexpand(true).build());
        footer.append(&remember);
        footer.append(&use_once);
        let choices = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["navigation-sidebar"])
            .build();
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.append(&choices);
        let no_matches = gtk::Label::builder()
            .label(crate::word("palette-no-formats"))
            .xalign(0.0)
            .visible(false)
            .css_classes(["dim-label"])
            .build();
        list.append(&no_matches);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .min_content_height(crate::layout_tokens::PICKER_ROW as i32)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        scrolled.set_hexpand(true);
        // The preview page: the format's name, then a page with the sentence that cites and
        // the entry under its heading, as the Mac and Windows draw it.
        let page_label = |classes: &[&str]| {
            gtk::Label::builder()
                .xalign(0.0)
                .yalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .selectable(false)
                .css_classes(classes.to_vec())
                .build()
        };
        let preview_title = page_label(&["heading"]);
        preview_title.set_text(&crate::word("picker-native-format-preview"));
        let preview = page_label(&["ibis-sample"]);
        let entry_heading = page_label(&["ibis-sample", "ibis-sample-heading"]);
        let entry = page_label(&["ibis-sample"]);
        let note = page_label(&["ibis-sample", "caption"]);
        note.set_visible(false);
        entry_heading.set_visible(false);
        entry.set_visible(false);
        let sheet = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .build();
        sheet.append(&preview);
        let divider = gtk::Separator::new(gtk::Orientation::Horizontal);
        note.bind_property("visible", &divider, "visible").sync_create().build();
        sheet.append(&divider);
        sheet.append(&note);
        sheet.append(&entry_heading);
        sheet.append(&entry);
        let paper = gtk::ScrolledWindow::builder()
            .child(&sheet)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .vexpand(true)
            .build();
        let side = gtk::Box::builder()
            .margin_top(design::GAP_SECTION)
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_SECTION)
            .hexpand(true)
            .build();
        side.append(&preview_title);
        side.append(&paper);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(design::GAP_SECTION)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .build();
        content.append(&scrolled);
        content.set_homogeneous(true);
        content.append(&side);
        let page = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::None)
            .vhomogeneous(false)
            .build();
        page.add_named(&content, Some("menu"));
        let selector = Rc::new(Self {
            button,
            button_label,
            page,
            footer,
            menu: content,
            toggled: RefCell::default(),
            read_menu: RefCell::default(),
            select: RefCell::default(),
            explain: RefCell::default(),
            why_label: RefCell::default(),
            find: find.clone(),
            reference_query: RefCell::default(),
            options_button,
            remember,
            use_once,
            choices,
            no_matches,
            preview,
            preview_title,
            entry_heading,
            entry,
            note,
            restore: RefCell::default(),
            previewed: RefCell::default(),
            read_preview: RefCell::default(),
            remember_label: RefCell::default(),
            options: RefCell::default(),
            generation: Cell::default(),
            menu_loaded: Cell::default(),
            revision: Cell::default(),
            scope: RefCell::default(),
            format: RefCell::default(),
            held: Cell::default(),
            remembered_owner: RefCell::default(),
        });
        selector.choices.connect_row_selected(glib::clone!(
            #[weak]
            selector,
            move |_, _| {
                if selector.menu_loaded.get() {
                    selector.selection_changed();
                }
            }
        ));
        selector.choices.connect_row_activated(glib::clone!(
            #[weak]
            selector,
            move |_, _| {
                selector.find.grab_focus_without_selecting();
            }
        ));
        selector.button.connect_clicked(glib::clone!(
            #[weak]
            selector,
            move |_| selector.popup()
        ));
        back.connect_clicked(glib::clone!(
            #[weak]
            selector,
            move |_| {
                selector.dismiss();
            }
        ));
        selector.remember.connect_clicked(glib::clone!(
            #[weak]
            selector,
            move |_| selector.accept(true)
        ));
        selector.use_once.connect_clicked(glib::clone!(
            #[weak]
            selector,
            move |_| selector.use_once()
        ));
        selector
    }

    fn selection_changed(&self) {
        if let Some(row) = self.choices.selected_row()
            && let Some(id) = self.selected_id()
        {
            self.find
                .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
            self.update_accept_buttons();
            self.preview_format(&id);
        }
    }

    fn selected_id(&self) -> Option<String> {
        let row = self.choices.selected_row()?;
        self.options
            .borrow()
            .iter()
            .find(|(option, _)| *option == row)
            .map(|(_, entry)| entry.id.clone())
    }

    /// Search keeps focus so that Return accepts and typing continues to filter the list.
    pub fn move_choice(&self, key: gtk::gdk::Key) -> bool {
        if !self.showing_menu() {
            return false;
        }
        let step = match key {
            gtk::gdk::Key::Down => 1,
            gtk::gdk::Key::Up => -1,
            _ => return false,
        };
        let choices = self.options.borrow();
        let Some(index) = choices
            .iter()
            .position(|(row, _)| self.choices.selected_row().as_ref() == Some(row))
        else {
            return true;
        };
        let (button, _) = &choices[index.saturating_add_signed(step).min(choices.len() - 1)];
        self.choices.select_row(Some(button));
        if let Some(viewport) = button
            .ancestor(gtk::Viewport::static_type())
            .and_downcast::<gtk::Viewport>()
        {
            viewport.scroll_to(button, None);
        }
        true
    }

    pub fn connect_toggled(&self, toggled: impl Fn(bool, &str) + 'static) {
        self.toggled.replace(Some(Box::new(toggled)));
    }

    pub fn is_open(&self) -> bool {
        self.reference_query.borrow().is_some()
    }

    pub fn reference_query(&self) -> String {
        self.reference_query
            .borrow()
            .clone()
            .unwrap_or_else(|| self.find.text().to_string())
    }

    pub fn popup(&self) {
        if self.is_open() || !self.button.is_sensitive() {
            return;
        }
        self.reference_query.replace(Some(self.find.text().to_string()));
        self.page.set_visible_child_name("menu");
        if let Some(toggled) = self.toggled.borrow().as_ref() {
            toggled(true, "");
        }
        self.read_menu();
    }

    pub fn connect_menu(&self, read: impl Fn() + 'static) {
        self.read_menu.replace(Some(Box::new(read)));
    }

    fn read_menu(&self) {
        if let Some(read) = self.read_menu.borrow().as_ref() {
            read();
        }
    }

    pub fn search_changed(&self) {
        self.page.set_visible_child(&self.menu);
        self.clear_menu();
        self.read_menu();
    }

    pub fn connect_select(&self, select: impl Fn(Choice) + 'static) {
        self.select.replace(Some(Box::new(select)));
    }

    pub fn use_once(&self) {
        self.accept(false);
    }

    fn accept(&self, remember: bool) {
        if !self.showing_menu()
            || !(if remember {
                self.remember.is_sensitive()
            } else {
                self.use_once.is_sensitive()
            })
        {
            return;
        }
        let Some(id) = self.selected_id() else {
            return;
        };
        if remember {
            let Some(expected) = self.scope.borrow().clone() else {
                return;
            };
            self.send(
                Choice::Change(PickerChangeFormatRequest::Remember { expected, format: id }),
                true,
            );
        } else {
            self.send(Choice::Once(Some(id)), true);
        }
    }

    fn send(&self, choice: Choice, dismiss: bool) {
        if dismiss {
            self.dismiss();
        }
        if let Some(send) = self.select.borrow().as_ref() {
            send(choice);
        }
    }

    fn clear_menu(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        self.find.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
        self.previewed.take();
        self.read_preview.take();
        self.remember_label.take();
        self.options_button.set_sensitive(false);
        self.remember.set_visible(false);
        self.use_once.set_sensitive(false);
        self.no_matches.set_visible(false);
        self.reset_preview();
        if self.showing_menu() && self.choices.focus_child().is_some() {
            self.find.grab_focus_without_selecting();
        }
        if self.menu_loaded.get() {
            self.restore.replace(self.selected_id());
        }
        self.menu_loaded.set(false);
        self.options.borrow_mut().clear();
        while let Some(child) = self.choices.first_child() {
            self.choices.remove(&child);
        }
    }

    pub fn dismiss(&self) -> bool {
        let Some(query) = self.reference_query.take() else {
            return false;
        };
        if let Some(why) = self.page.child_by_name("why") {
            self.page.remove(&why);
        }
        self.clear_menu();
        self.restore.take();
        if let Some(toggled) = self.toggled.borrow().as_ref() {
            toggled(false, &query);
        }
        true
    }

    pub fn connect_why(&self, explain: impl Fn() + 'static) {
        self.explain.replace(Some(Box::new(explain)));
    }

    pub fn why_request(&self) -> Option<PickerWhyFormatRequest> {
        (self.why_label.borrow().is_some() && self.showing_menu()).then(|| PickerWhyFormatRequest {
            revision: self.revision.get(),
        })
    }

    fn showing_menu(&self) -> bool {
        self.is_open() && self.page.visible_child().as_ref() == Some(self.menu.upcast_ref::<gtk::Widget>())
    }

    pub fn show_why(
        self: &Rc<Self>,
        request: PickerWhyFormatRequest,
        why: PickerWhyFormat,
        use_once: impl Fn(Option<String>) + Clone + 'static,
        make_default: impl Fn(PickerChangeFormatRequest) + Clone + 'static,
    ) {
        if self
            .why_request()
            .is_none_or(|active| active.revision != request.revision)
        {
            return;
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        content.set_margin_top(design::GAP_GROUP);
        content.set_margin_bottom(design::GAP_GROUP);
        content.set_margin_start(design::GAP_GROUP);
        content.set_margin_end(design::GAP_GROUP);
        let label = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .build()
        };
        let title = label(&why.title);
        title.add_css_class("title-4");
        content.append(&title);
        content.append(&label(&why.reason));
        for option in why.options {
            content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            let name = label(&option.name);
            name.add_css_class("heading");
            content.append(&name);
            let context = label(&option.label);
            context.add_css_class("dim-label");
            content.append(&context);
            let preview = label(
                &option
                    .text
                    .unwrap_or_else(|| crate::word("picker-native-format-preview-unavailable")),
            );
            preview.set_selectable(true);
            content.append(&preview);
            let buttons = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
            buttons.set_halign(gtk::Align::Start);
            if let Some(once) = option.use_once {
                let button = gtk::Button::with_label(&why.use_once_label);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = selector)]
                    self,
                    #[strong]
                    use_once,
                    move |_| {
                        selector.dismiss();
                        use_once(once.id.clone());
                    }
                ));
                buttons.append(&button);
            }
            if let Some(request) = option.make_default {
                let button = gtk::Button::with_label(&why.make_default_label);
                button.connect_clicked(glib::clone!(
                    #[weak(rename_to = selector)]
                    self,
                    #[strong]
                    make_default,
                    move |_| {
                        selector.dismiss();
                        make_default(request.clone());
                    }
                ));
                buttons.append(&button);
            }
            if buttons.first_child().is_some() {
                content.append(&buttons);
            }
        }
        let comparison = gtk::ScrolledWindow::builder()
            .child(&content)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        if let Some(old) = self.page.child_by_name("why") {
            self.page.remove(&old);
        }
        self.page.add_named(&comparison, Some("why"));
        self.page.set_visible_child(&comparison);
        self.use_once.set_sensitive(false);
        self.remember.set_sensitive(false);
        self.options_button.set_menu_model(Some(&Self::preview_menu()));
        comparison.grab_focus();
    }

    fn preview_menu() -> gio::Menu {
        let menu = gio::Menu::new();
        menu.append(Some(&crate::word("picker-why-show-preview")), Some("format.preview"));
        menu
    }

    pub fn menu_request(&self) -> Option<(u64, PickerFormatMenuRequest)> {
        (self.showing_menu() && !self.menu_loaded.get()).then(|| {
            (
                self.generation.get(),
                PickerFormatMenuRequest {
                    query: self.find.text().to_string(),
                    revision: self.revision.get(),
                    selection: self.restore.borrow().clone(),
                },
            )
        })
    }

    pub fn show_menu(
        self: &Rc<Self>,
        generation: u64,
        request: &PickerFormatMenuRequest,
        menu: PickerFormatMenu,
        preview: impl Fn() + 'static,
    ) {
        if self.menu_request().is_none_or(|(current, active)| {
            current != generation || active.revision != request.revision || active.query != request.query
        }) {
            return;
        }
        self.configure_options(&menu);
        self.remember.set_visible(menu.remember_label.is_some());
        if let Some(label) = &menu.remember_label {
            self.remember.set_label(label);
        }
        self.remember_label.replace(menu.remember_label);
        self.read_preview.replace(Some(Box::new(preview)));
        self.restore.take();
        for group in menu.groups {
            self.choices.append(
                &gtk::ListBoxRow::builder()
                    .selectable(false)
                    .activatable(false)
                    .focusable(false)
                    .child(&heading(&group.label))
                    .build(),
            );
            for entry in group.formats {
                let row = self.option(&entry);
                self.options.borrow_mut().push((row.clone(), entry));
                self.choices.append(&row);
            }
        }
        self.no_matches.set_visible(menu.preferred_selection.is_none());
        self.reset_preview();
        if let Some((row, _)) = self
            .options
            .borrow()
            .iter()
            .find(|(_, entry)| Some(&entry.id) == menu.preferred_selection.as_ref())
        {
            self.choices.select_row(Some(row));
        }
        self.menu_loaded.set(true);
        self.selection_changed();
    }

    fn configure_options(self: &Rc<Self>, menu: &PickerFormatMenu) {
        let model = gio::Menu::new();
        let actions = gio::SimpleActionGroup::new();
        let add = |section: &gio::Menu, label: &str, name: &str, choice: Choice, dismiss| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(glib::clone!(
                #[weak(rename_to = selector)]
                self,
                move |_, _| selector.send(choice.clone(), dismiss)
            ));
            actions.add_action(&action);
            section.append(Some(label), Some(&format!("format.{name}")));
        };
        if let Some(expected) = self.scope.borrow().as_ref().filter(|_| !menu.projects.is_empty()) {
            let projects = gio::Menu::new();
            for (index, (label, project)) in std::iter::once((menu.no_project_label.as_str(), None))
                .chain(
                    menu.projects
                        .iter()
                        .map(|project| (project.as_str(), Some(project.clone()))),
                )
                .enumerate()
            {
                add(
                    &projects,
                    label,
                    &format!("project-{index}"),
                    Choice::Change(PickerChangeFormatRequest::SelectProject {
                        expected: expected.clone(),
                        project,
                    }),
                    false,
                );
            }
            model.append_submenu(Some(&menu.project_label), &projects);
        }
        if !menu.locales.is_empty() {
            let locales = gio::Menu::new();
            for (index, (label, locale)) in std::iter::once((menu.default_locale_label.as_str(), None))
                .chain(
                    menu.locales
                        .iter()
                        .map(|locale| (locale.label.as_str(), Some(locale.id.clone()))),
                )
                .enumerate()
            {
                add(
                    &locales,
                    label,
                    &format!("locale-{index}"),
                    Choice::Change(PickerChangeFormatRequest::CitationLocale { locale }),
                    false,
                );
            }
            model.append_submenu(Some(&menu.locale_label), &locales);
        }
        if self.held.get() {
            add(
                &model,
                &crate::word("picker-pick-heading-default"),
                "default",
                Choice::Once(None),
                true,
            );
        }
        if let (Some(owner), Some(expected)) = (self.remembered_owner.borrow().as_deref(), self.scope.borrow().clone())
        {
            let label = crate::word_with("picker-native-forget-format", &[("app", owner)]);
            add(
                &model,
                &label,
                "forget",
                Choice::Change(PickerChangeFormatRequest::Forget { expected }),
                false,
            );
        }
        if let Some(label) = self.why_label.borrow().as_deref() {
            let explain = gio::SimpleAction::new("why", None);
            explain.connect_activate(glib::clone!(
                #[weak(rename_to = selector)]
                self,
                move |_, _| {
                    if let Some(explain) = selector.explain.borrow().as_ref() {
                        explain();
                    }
                }
            ));
            actions.add_action(&explain);
            model.append(Some(label), Some("format.why"));
        }
        let restore = gio::SimpleAction::new("preview", None);
        restore.connect_activate(glib::clone!(
            #[weak(rename_to = selector)]
            self,
            #[strong]
            model,
            move |_, _| {
                selector.page.set_visible_child(&selector.menu);
                selector.options_button.set_menu_model(Some(&model));
                selector.update_accept_buttons();
                selector.find.grab_focus_without_selecting();
            }
        ));
        actions.add_action(&restore);
        self.options_button.insert_action_group("format", Some(&actions));
        self.options_button.set_menu_model(Some(&model));
        self.options_button.set_sensitive(model.n_items() > 0);
    }

    fn option(self: &Rc<Self>, entry: &PickerFormatOption) -> gtk::ListBoxRow {
        let id = &entry.id;
        let name = &entry.name;
        let label = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .build();
        let current = self.format.borrow().as_deref() == Some(id);
        let check = gtk::Image::builder()
            .icon_name("object-select-symbolic")
            .opacity(if current { 1.0 } else { 0.0 })
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let face = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        face.append(&check);
        face.append(&label);
        let option = gtk::ListBoxRow::builder()
            .child(&face)
            .tooltip_text(name)
            .focus_on_click(false)
            .build();
        option.update_property(&[gtk::accessible::Property::Label(name)]);
        if current {
            option.update_property(&[gtk::accessible::Property::Description(&crate::word(
                "picker-format-current",
            ))]);
        }
        let pin_label = crate::word(if entry.pinned {
            "picker-format-unpin"
        } else {
            "picker-format-pin"
        });
        let pin = crate::picker::rows::row_action(
            if entry.pinned {
                "starred-symbolic"
            } else {
                "non-starred-symbolic"
            },
            &pin_label,
        );
        let choice = Choice::Change(PickerChangeFormatRequest::Pin {
            format: id.clone(),
            pinned: !entry.pinned,
        });
        pin.connect_clicked(glib::clone!(
            #[weak(rename_to = selector)]
            self,
            move |_| selector.send(choice.clone(), false)
        ));
        face.append(&pin);

        let pointer = gtk::EventControllerMotion::new();
        pointer.connect_motion(glib::clone!(
            #[weak(rename_to = selector)]
            self,
            #[to_owned]
            id,
            move |_, _, _| selector.preview_format(&id)
        ));
        pointer.connect_leave(glib::clone!(
            #[weak(rename_to = selector)]
            self,
            move |_| {
                if let Some(selected) = selector.selected_id() {
                    selector.preview_format(&selected);
                }
            }
        ));
        option.add_controller(pointer);
        option
    }

    fn preview_format(&self, id: &str) {
        if self.previewed.borrow().as_deref() == Some(id) {
            return;
        }
        self.previewed.replace(Some(id.to_owned()));
        self.reset_preview();
        if let Some(read) = self.read_preview.borrow().as_ref() {
            read();
        }
    }

    fn update_accept_buttons(&self) {
        let selected = self.selected_id();
        self.use_once.set_sensitive(selected.is_some());
        self.remember.set_sensitive(
            self.remember_label.borrow().is_some()
                && self
                    .options
                    .borrow()
                    .iter()
                    .any(|(_, entry)| entry.can_remember && selected.as_deref() == Some(&entry.id)),
        );
    }

    fn reset_preview(&self) {
        self.preview.set_tooltip_text(None);
        let message = if self.no_matches.is_visible() {
            "picker-native-format-preview-unavailable"
        } else {
            "picker-native-format-preview"
        };
        self.preview.set_text(&crate::word(message));
        self.preview_title
            .set_text(&crate::word("picker-native-format-preview"));
        self.entry_heading.set_visible(false);
        self.entry.set_visible(false);
        self.note.set_visible(false);
    }

    pub fn preview_request(&self) -> Option<(u64, PickerFormatPreviewRequest)> {
        self.previewed
            .borrow()
            .as_ref()
            .filter(|_| self.showing_menu())
            .map(|id| {
                (
                    self.generation.get(),
                    PickerFormatPreviewRequest {
                        id: id.clone(),
                        revision: self.revision.get(),
                    },
                )
            })
    }

    pub fn show_preview(&self, generation: u64, request: &PickerFormatPreviewRequest, shown: Option<Sample>) {
        if !self.preview_request().is_some_and(|(current, active)| {
            current == generation && active.revision == request.revision && active.id == request.id
        }) {
            return;
        }
        let options = self.options.borrow();
        let name = options
            .iter()
            .find(|(_, entry)| entry.id == request.id)
            .map(|(_, entry)| entry.name.as_str());
        self.preview_title
            .set_text(name.unwrap_or(&crate::word("picker-native-format-preview")));
        let Some(shown) = shown else {
            self.preview
                .set_text(&crate::word("picker-native-format-preview-unavailable"));
            return;
        };
        self.preview.set_tooltip_text(Some(&shown.citation));
        self.preview.set_markup(&shown.sentence);
        if let Some((heading, body)) = &shown.entry {
            self.entry_heading.set_text(heading);
            self.entry.set_markup(body);
            let indent = if shown.hanging_indent { -design::ICON_LEAD } else { 0 };
            self.entry.layout().set_indent(indent * gtk::pango::SCALE);
        }
        self.entry_heading.set_visible(shown.entry.is_some());
        self.entry.set_visible(shown.entry.is_some());
        if let Some(note) = &shown.note {
            self.note.set_markup(note);
        }
        self.note.set_visible(shown.note.is_some());
    }

    pub fn confirm(&self, state: &PickerState) -> bool {
        let (screen, revision) = (&state.screen, state.revision);
        let changed = self.revision.replace(revision) != revision;
        if changed {
            if self.is_open() && !self.showing_menu() {
                self.page.set_visible_child(&self.menu);
            }
            self.clear_menu();
        }
        self.why_label.replace(
            action(screen, PickerActionId::WhyFormat)
                .filter(|why| why.enabled)
                .map(|why| why.label.clone()),
        );
        self.scope.replace(state.format_scope.clone());
        self.format.replace(state.format.clone());
        self.held.set(state.format_held);
        self.remembered_owner.replace(screen.remembered_format_owner.clone());
        self.button_label.set_text(&screen.format_name);
        self.button
            .set_sensitive(action(screen, PickerActionId::Format).is_some_and(|action| action.enabled));
        self.button.set_tooltip_text(screen.format_context.as_deref());
        self.button
            .update_property(&[gtk::accessible::Property::Label(&screen.format_accessibility_label)]);
        changed && self.showing_menu()
    }
}

fn heading(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .accessible_role(gtk::AccessibleRole::Heading)
        .css_classes(["caption-heading", "dim-label", "ibis-menu-heading"])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_sample_keeps_the_engine_typography_and_escapes_plain_text() {
        let result = serde_json::from_value(serde_json::json!({
            "citation": {"label":"Note", "text":"Vale & Lin", "display":{"nodes":[]}},
            "entry": {"label":"Entry", "text":"Maps <2025>", "display":{"nodes":[{
                "content":[{"text":"Maps <2025>", "italic":true}], "blocks":[]
            }]}},
            "sample":{"before":"A & B", "after":".", "note_mark":"1",
                      "heading":"References", "hanging_indent":true}
        }))
        .unwrap();
        let page = Sample::from_result(result).unwrap();
        assert_eq!(page.entry.unwrap().1, "<i>Maps &lt;2025&gt;</i>");
        assert!(page.hanging_indent);
        assert_eq!(page.sentence, "A &amp; B<sup>1</sup>.");
        assert_eq!(page.note.as_deref(), Some("1 Vale &amp; Lin"));
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn format_menu_and_preview_ignore_stale_queries_revisions_and_closed_chooser() {
        use ibis_core::contract::picker::PickerFormatOption;

        let search = gtk::Entry::new();
        let selector = Selector::new(&search);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(&search);
        column.append(&selector.button);
        column.append(&selector.page);
        let window = gtk::Window::builder().child(&column).build();
        let sample = |citation: &str| {
            Some(Sample {
                citation: citation.to_owned(),
                sentence: citation.to_owned(),
                entry: None,
                hanging_indent: false,
                note: None,
            })
        };
        let groups = || PickerFormatMenu {
            groups: vec![ibis_core::contract::picker::PickerFormatGroup {
                label: "Citation keys".to_owned(),
                formats: vec![PickerFormatOption {
                    id: "pandoc".to_owned(),
                    name: "Pandoc".to_owned(),
                    pinned: false,
                    can_remember: false,
                }],
            }],
            preferred_selection: Some("pandoc".to_owned()),
            remembered_format: None,
            remember_label: None,
            projects: Vec::new(),
            project_label: String::new(),
            no_project_label: String::new(),
            locales: Vec::new(),
            locale_label: String::new(),
            default_locale_label: String::new(),
        };
        selector.button.set_sensitive(true);
        window.present();
        selector.popup();
        let (generation, request) = selector.menu_request().expect("an open menu");
        selector.revision.set(request.revision + 1);
        selector.show_menu(generation, &request, groups(), || {});
        assert!(
            selector.options.borrow().is_empty(),
            "an old revision replaced the choices"
        );

        let (generation, request) = selector.menu_request().unwrap();
        selector.show_menu(generation, &request, groups(), || {});
        let (generation, preview) = selector.preview_request().expect("a focused format");
        assert_eq!(preview.id, "pandoc");
        selector.show_preview(generation, &preview, sample("[@invented]"));
        assert_eq!(selector.preview.text(), "[@invented]");
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while selector.preview.width() == 0 && std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
        }
        let row = selector
            .choices
            .selected_row()
            .unwrap()
            .compute_bounds(&window)
            .unwrap();
        let example = selector.preview.compute_bounds(&window).unwrap();
        assert!((row.y()..row.y() + row.height()).contains(&example.center().y()));
        let older = PickerFormatPreviewRequest {
            id: preview.id.clone(),
            revision: preview.revision - 1,
        };
        selector.show_preview(generation, &older, sample("old citation"));
        assert_eq!(selector.preview.text(), "[@invented]");

        // A keyboard user can be on the pin when its reply rebuilds this group.
        let pin = selector
            .choices
            .selected_row()
            .unwrap()
            .child()
            .unwrap()
            .last_child()
            .unwrap();
        assert!(pin.grab_focus());
        assert!(selector.choices.selected_row().unwrap().is_selected());
        selector.find.set_text("zzqxv");
        selector.search_changed();
        assert!(
            gtk::prelude::GtkWindowExt::focus(&window)
                .is_some_and(|focus| focus == search || focus.is_ancestor(&search)),
            "rebuilding a focused format row lost Search"
        );
        assert!(
            selector.options.borrow().is_empty(),
            "choices remained active while searching"
        );
        selector.show_preview(generation, &preview, sample("late citation"));
        assert_eq!(selector.preview.text(), crate::word("picker-native-format-preview"));
        let (empty_generation, empty) = selector.menu_request().unwrap();
        let mut menu = groups();
        menu.groups.clear();
        menu.preferred_selection = None;
        selector.show_menu(empty_generation, &empty, menu, || {});
        assert!(selector.no_matches.is_visible());
        assert_eq!(
            selector.preview.text(),
            crate::word("picker-native-format-preview-unavailable")
        );

        selector.find.set_text("pandoc");
        selector.find.set_text("");
        selector.search_changed();
        selector.show_menu(generation, &request, groups(), || {});
        assert!(
            selector.options.borrow().is_empty(),
            "returning to a query accepted its earlier reply"
        );
        let (generation, request) = selector.menu_request().unwrap();
        assert!(!selector.no_matches.is_visible());
        assert!(selector.dismiss());
        selector.show_menu(generation, &request, groups(), || {});
        assert!(
            selector.options.borrow().is_empty(),
            "the closed chooser accepted a reply"
        );
        // A pointer crossing another choice on its way to the footer may preview
        // that choice, but both acceptance paths must keep the explicit selection.
        let accepted = Rc::new(RefCell::new(None));
        selector.connect_select(glib::clone!(
            #[strong]
            accepted,
            move |choice| {
                accepted.replace(Some(choice));
            }
        ));
        selector.scope.replace(Some(PickerFormatScope {
            format: None,
            from: ibis_core::destination::FormatFrom::Suggestion,
            kind: ibis_core::destination::FormatKind::Documents,
            usual_format: None,
            usual_suggested: false,
            remembers_for: Some("invented".into()),
            remembered_for: None,
            project: None,
            requires_bibliography: false,
        }));
        let accepting_menu = |preferred_selection| {
            let mut menu = groups();
            menu.preferred_selection = preferred_selection;
            menu.remember_label = Some(crate::word("picker-format-remember-app"));
            menu.groups[0].formats.push(PickerFormatOption {
                id: "apa".into(),
                name: "APA".into(),
                pinned: false,
                can_remember: true,
            });
            menu
        };
        for remember in [false, true] {
            selector.popup();
            let (generation, request) = selector.menu_request().unwrap();
            selector.show_menu(generation, &request, accepting_menu(Some("pandoc".into())), || {});
            assert!(selector.move_choice(gtk::gdk::Key::Down));
            selector.find.set_text("a");
            selector.search_changed();
            let (generation, request) = selector.menu_request().unwrap();
            assert_eq!(request.selection.as_deref(), Some("apa"));
            selector.show_menu(generation, &request, accepting_menu(request.selection.clone()), || {});
            selector.preview_format("pandoc");
            assert_eq!(selector.preview_request().unwrap().1.id, "pandoc");
            assert!(selector.remember.is_sensitive());
            selector.accept(remember);
            match (remember, accepted.take()) {
                (true, Some(Choice::Change(PickerChangeFormatRequest::Remember { format, .. })))
                | (false, Some(Choice::Once(Some(format)))) => assert_eq!(format, "apa"),
                _ => panic!("the selected format was not applied"),
            }
        }
        window.close();
    }
}
