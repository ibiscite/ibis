use crate::engine::{OpenedLibrary, SettingsState, absolute_filename};
use crate::word;
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::settings::{OptionLabel, SearchGlyph};
use ibis_engine::catalogue;
use ibis_engine::settings::declaration::{self, Declaration, DesktopControl, DesktopPlatform, PageId, Row};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

pub struct Settings {
    window: adw::PreferencesWindow,
    shortcut: adw::ActionRow,
    library: adw::ActionRow,
    active_source: adw::ActionRow,
    choose: gtk::Button,
    problem: adw::ActionRow,
    files: Rc<RefCell<FileOptions>>,
    symbol: Option<Rc<SymbolChoice>>,
}

#[derive(Default)]
struct FileOptions {
    extensions: Vec<String>,
    folder: Option<gio::File>,
}

impl Settings {
    pub fn new(
        parent: &adw::ApplicationWindow,
        select: impl Fn(String) + 'static,
        select_symbol: impl Fn(SearchGlyph) + 'static,
    ) -> Self {
        let window = adw::PreferencesWindow::builder()
            .title(word("shortcuts-command-settings"))
            .transient_for(parent)
            .destroy_with_parent(true)
            .hide_on_close(true)
            .modal(true)
            .default_width(540)
            .default_height(420)
            .build();
        window.set_application(parent.application().as_ref());

        let shortcut = adw::ActionRow::builder().use_markup(false).build();
        let library = adw::ActionRow::builder()
            .subtitle(word("library-checking"))
            .use_markup(false)
            .build();
        let choose = gtk::Button::builder()
            .label(word("picker-choose-library-menu"))
            .valign(gtk::Align::Center)
            .sensitive(false)
            .build();
        library.add_suffix(&choose);
        let active_source = adw::ActionRow::builder().use_markup(false).visible(false).build();
        let problem = adw::ActionRow::builder().use_markup(false).visible(false).build();
        let select_symbol = Rc::new(select_symbol);
        let mut symbol = None;

        let declaration = declaration::desktop(DesktopPlatform::Linux, catalogue::language())
            .unwrap_or_else(|id| panic!("missing settings word {id}"));
        let text = |id| declaration.words[id].as_str();

        for page in &declaration.pages {
            let icon = match page.id {
                PageId::General => "preferences-system-symbolic",
                PageId::Libraries => "folder-documents-symbolic",
                PageId::Appearance => "preferences-desktop-theme-symbolic",
            };
            let shown = adw::PreferencesPage::builder()
                .title(text(page.title))
                .icon_name(icon)
                .build();
            for group in &page.groups {
                let section = adw::PreferencesGroup::new();
                if let Some(title) = group.title {
                    section.set_title(text(title));
                }
                for row in &group.rows {
                    let label = text(row.label);
                    match row.control {
                        DesktopControl::ShortcutStatus => {
                            shortcut.set_title(label);
                            section.add(&shortcut);
                        }
                        DesktopControl::LibraryList => {
                            library.set_title(label);
                            section.add(&library);
                            section.add(&active_source);
                            section.add(&problem);
                        }
                        DesktopControl::SearchGlyphChoice { options, .. } => {
                            let picker = SymbolChoice::new(row, options, &declaration, Rc::clone(&select_symbol));
                            section.add(&picker.row);
                            symbol = Some(picker);
                        }
                    }
                }
                shown.add(&section);
            }
            window.add(&shown);
        }

        let files = Rc::new(RefCell::new(FileOptions::default()));
        let select = Rc::new(select);
        choose.connect_clicked(glib::clone!(
            #[weak]
            window,
            #[weak]
            choose,
            #[weak]
            problem,
            #[strong]
            files,
            move |_| {
                problem.set_visible(false);
                let files = files.borrow();
                choose_file(
                    &window,
                    &files.extensions,
                    files.folder.as_ref(),
                    glib::clone!(
                        #[weak]
                        choose,
                        #[weak]
                        problem,
                        #[strong]
                        select,
                        move |choice| match choice {
                            FileChoice::Selected(path) => {
                                choose.set_sensitive(false);
                                select(path);
                            }
                            FileChoice::Dismissed => {
                                choose.grab_focus();
                            }
                            FileChoice::Unavailable => {
                                show_problem(&problem, "settings-choice-failed");
                                choose.grab_focus();
                            }
                        }
                    ),
                );
            }
        ));

        Self {
            window,
            shortcut,
            library,
            active_source,
            choose,
            problem,
            files,
            symbol,
        }
    }

    pub fn present(&self, shortcut: Option<&str>) {
        self.set_shortcut(shortcut);
        self.problem.set_visible(false);
        self.choose.set_sensitive(false);
        if let Some(symbol) = &self.symbol {
            symbol.set_enabled(false);
        }
        self.window.present();
    }

    pub fn connect_hidden(&self, hidden: impl Fn() + 'static) {
        self.window.connect_hide(move |_| hidden());
    }

    pub fn is_visible(&self) -> bool {
        self.window.is_visible()
    }

    pub fn set_shortcut(&self, status: Option<&str>) {
        let value = status.map_or_else(|| word("shortcuts-refusal-unavailable"), str::to_owned);
        self.shortcut.set_subtitle(&value);
    }

    pub fn saved(&self, state: &SettingsState, active: Option<&OpenedLibrary>) {
        if let Some(symbol) = &self.symbol {
            symbol.confirm(state.preferences.search_glyph.id());
        }
        let name = match state.libraries.first() {
            Some(library) if library.missing => {
                catalogue::text("app-tray-file-missing", None, &[("name", &library.name)])
                    .unwrap_or_else(|| library.name.clone())
            }
            Some(library) => catalogue::text("session-saved", None, &[("name", &library.name)])
                .unwrap_or_else(|| library.name.clone()),
            None => word("library-none-chosen"),
        };
        let label = if state.libraries.first().is_some_and(|library| library.missing) {
            "picker-find-source-unnamed"
        } else {
            "picker-choose-library-menu"
        };
        self.choose.set_label(&word(label));
        let file = state.libraries.first().and_then(|library| library.file.as_deref());
        self.files.replace(FileOptions {
            extensions: state.library_extensions.clone(),
            folder: file.and_then(|path| Path::new(path).parent()).map(gio::File::for_path),
        });
        self.library.set_subtitle(&name);
        self.library.set_tooltip_text(file);
        let active = active.filter(|active| {
            active.condition == "ready"
                && state
                    .libraries
                    .first()
                    .is_none_or(|saved| active.name != saved.name || active.file != saved.file)
        });
        if let Some(active) = active {
            let label = catalogue::text("picker-using-shorthand", None, &[("value", &active.name)])
                .unwrap_or_else(|| active.name.clone());
            self.active_source.set_title(&label);
        }
        self.active_source.set_visible(active.is_some());
        self.problem.set_visible(false);
        self.choose.set_sensitive(true);
    }

    pub fn reject(&self) {
        show_problem(&self.problem, "settings-choice-failed");
        self.choose.set_sensitive(true);
        self.choose.grab_focus();
    }

    pub fn rejected_symbol(&self) {
        if let Some(symbol) = &self.symbol {
            symbol.row.set_subtitle(&word("settings-choice-failed"));
            symbol.set_enabled(true);
        }
    }

    pub fn unavailable(&self) {
        if let Some(symbol) = &self.symbol {
            symbol.set_enabled(false);
        }
        self.active_source.set_visible(false);
        show_problem(&self.problem, "settings-read-failed");
        self.choose.set_sensitive(false);
    }
}

struct SymbolChoice {
    row: adw::ActionRow,
    control: gtk::MenuButton,
    action: gio::SimpleAction,
    options: Vec<(&'static str, String)>,
}

impl SymbolChoice {
    fn new(
        row: &Row<DesktopControl>,
        options: &[OptionLabel],
        declaration: &Declaration<DesktopControl>,
        select: Rc<impl Fn(SearchGlyph) + 'static>,
    ) -> Rc<Self> {
        let label = declaration.words[row.label].as_str();
        let help = declaration.words[row.help].as_str();
        let options: Vec<_> = options
            .iter()
            .map(|option| (option.id, declaration.words[option.label].clone()))
            .collect();
        let menu = gio::Menu::new();
        for (id, label) in &options {
            let item = gio::MenuItem::new(Some(label), None);
            item.set_action_and_target_value(Some("symbol.choose"), Some(&(*id).to_variant()));
            menu.append_item(&item);
        }
        let action = gio::SimpleAction::new_stateful("choose", Some(glib::VariantTy::STRING), &"".to_variant());
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        let control = gtk::MenuButton::builder()
            .valign(gtk::Align::Center)
            .menu_model(&menu)
            .label("")
            .build();
        control.insert_action_group("symbol", Some(&actions));
        control.update_property(&[gtk::accessible::Property::Label(label)]);
        let row = adw::ActionRow::builder().title(label).tooltip_text(help).build();
        row.add_suffix(&control);
        row.set_activatable_widget(Some(&control));
        let choice = Rc::new(Self {
            row,
            control,
            action,
            options,
        });
        choice.set_enabled(false);
        choice.action.connect_activate(glib::clone!(
            #[weak]
            choice,
            move |action, target| {
                if let Some(id) = target.and_then(|value| value.str())
                    && action.state().and_then(|state| state.get::<String>()).as_deref() != Some(id)
                    && let Some(symbol) = SearchGlyph::from_id(id)
                {
                    choice.set_enabled(false);
                    select(symbol);
                }
            }
        ));
        choice
    }

    fn confirm(&self, saved: &str) {
        let known = self.options.iter().find(|(id, _)| *id == saved);
        self.action.set_state(&known.map_or("", |(id, _)| *id).to_variant());
        self.control.set_label(known.map_or("", |(_, label)| label.as_str()));
        self.row.set_subtitle("");
        self.set_enabled(true);
    }

    fn set_enabled(&self, enabled: bool) {
        self.action.set_enabled(enabled);
        self.control.set_sensitive(enabled);
    }
}

fn show_problem(row: &adw::ActionRow, message: &str) {
    row.set_title(&word(message));
    row.set_visible(true);
}

pub enum FileChoice {
    Selected(String),
    Dismissed,
    Unavailable,
}

pub fn choose_file(
    parent: &impl IsA<gtk::Window>,
    extensions: &[String],
    folder: Option<&gio::File>,
    selected: impl FnOnce(FileChoice) + 'static,
) {
    let dialog = gtk::FileDialog::builder()
        .title(word("picker-open-library"))
        .modal(true)
        .build();
    dialog.set_initial_folder(folder);
    if !extensions.is_empty() {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&word("app-tray-library")));
        for extension in extensions {
            filter.add_suffix(extension);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
    }
    dialog.open(Some(parent), gio::Cancellable::NONE, move |file| {
        selected(match file {
            Ok(file) => file
                .path()
                .and_then(|path| absolute_filename(path.as_os_str()).ok())
                .map_or(FileChoice::Unavailable, FileChoice::Selected),
            Err(error) if error.matches(gtk::DialogError::Dismissed) || error.matches(gio::IOErrorEnum::Cancelled) => {
                FileChoice::Dismissed
            }
            Err(_) => FileChoice::Unavailable,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn builds_settings_from_the_full_gtk_declaration() {
        adw::init().unwrap();
        let parent = adw::ApplicationWindow::builder().build();
        let settings = Settings::new(
            &parent,
            |_| panic!("opening Settings saved a library"),
            |_| panic!("opening Settings saved a symbol"),
        );
        let declaration = declaration::desktop(DesktopPlatform::Linux, catalogue::language()).unwrap();
        for page in declaration.pages {
            for row in page.groups.into_iter().flat_map(|group| group.rows) {
                let title = match row.control {
                    DesktopControl::ShortcutStatus => settings.shortcut.title(),
                    DesktopControl::LibraryList => settings.library.title(),
                    DesktopControl::SearchGlyphChoice { .. } => settings.symbol.as_ref().unwrap().row.title(),
                };
                assert_eq!(title.as_str(), declaration.words[row.label]);
            }
        }
        settings.window.close();
        parent.close();
    }

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn search_symbol_selects_only_recognised_saved_ids_and_saves_once() {
        adw::init().unwrap();
        let declaration = declaration::desktop(DesktopPlatform::Linux, ibis_core::contract::Language::English).unwrap();
        let row = declaration
            .pages
            .iter()
            .flat_map(|page| &page.groups)
            .flat_map(|group| &group.rows)
            .find(|row| row.id == declaration::RowId::SearchGlyph)
            .unwrap();
        let DesktopControl::SearchGlyphChoice { options, .. } = row.control else {
            panic!("the search symbol is a choice");
        };
        let requests = Rc::new(RefCell::new(Vec::new()));
        let selected = Rc::clone(&requests);
        let choice = SymbolChoice::new(
            row,
            options,
            &declaration,
            Rc::new(move |glyph| {
                selected.borrow_mut().push(glyph);
            }),
        );

        choice.confirm("future-symbol");
        assert_eq!(choice.action.state().unwrap().str(), Some(""));
        assert!(requests.borrow().is_empty());

        let glyph = SearchGlyph::Magnifier;
        choice.action.activate(Some(&glyph.id().to_variant()));
        assert_eq!(*requests.borrow(), [glyph]);
        assert!(!choice.control.is_sensitive());

        choice.confirm(glyph.id());
        assert_eq!(choice.action.state().unwrap().str(), Some(glyph.id()));
        choice.action.activate(Some(&glyph.id().to_variant()));
        assert_eq!(*requests.borrow(), [glyph]);
        assert!(choice.control.is_sensitive());
    }
}
