use super::*;
use ibis_core::contract::home::{HomeDocumentTools, HomeSave};

const RECENT_LIMIT: usize = 8;

fn system_recents() -> Option<gtk::RecentManager> {
    // Isolated profiles and capture sessions have their own in-memory history.
    (std::env::var_os("IBIS_CONFIG_DIR").is_none_or(|value| value.is_empty())
        && std::env::var_os("IBIS_TEST_PROFILE").is_none_or(|value| value == "0"))
    .then(gtk::RecentManager::default)
}

fn persistent_recent(path: &std::path::Path) -> bool {
    path.is_absolute() && !path.starts_with(std::env::temp_dir())
}

fn filename(file: &HomeSave) -> String {
    format!("{}.{}", file.basename, file.extension)
}

impl Home {
    pub(super) fn remember_document(&self, path: &str) {
        let mut recent = self.recent_documents.borrow_mut();
        recent.retain(|known| known != path);
        recent.insert(0, path.to_owned());
        recent.truncate(RECENT_LIMIT);
        if persistent_recent(std::path::Path::new(path))
            && let Some(manager) = system_recents()
        {
            manager.add_item(&gio::File::for_path(path).uri());
        }
    }

    pub(super) fn recent_documents(&self, extensions: &[String]) -> Vec<String> {
        let mut paths: Vec<_> = self.recent_documents.borrow().iter().map(PathBuf::from).collect();
        if let (Some(manager), Some(app)) = (system_recents(), glib::application_name()) {
            let mut items = manager.items();
            items.sort_by_key(|item| std::cmp::Reverse(item.modified().to_unix()));
            paths.extend(
                items
                    .into_iter()
                    .filter(|item| !item.is_private_hint() && item.has_application(&app))
                    .filter_map(|item| gio::File::for_uri(&item.uri()).path())
                    .filter(|path| persistent_recent(path)),
            );
        }
        let mut seen = HashSet::new();
        paths
            .into_iter()
            .filter(|path| {
                path.extension()
                    .is_some_and(|ext| extensions.iter().any(|known| ext.eq_ignore_ascii_case(known.as_str())))
                    && path.is_file()
                    && seen.insert(path.clone())
            })
            .filter_map(|path| path.into_os_string().into_string().ok())
            .take(RECENT_LIMIT)
            .collect()
    }

    fn style(&self, section: HomeSection) -> Option<String> {
        self.styles.borrow()[slot(section)].clone()
    }

    pub(super) fn show_style(self: &Rc<Self>, model: &HomeModel, section: HomeSection, items: Vec<ItemRef>) {
        let names: Vec<_> = std::iter::once(model.words.default_style.as_str())
            .chain(model.styles.iter().map(|style| style.label.as_str()))
            .collect();
        let row = adw::ComboRow::builder()
            .title(&model.words.citation_style)
            .model(&gtk::StringList::new(&names))
            .enable_search(true)
            .build();
        let ids: Vec<_> = std::iter::once(None)
            .chain(model.styles.iter().map(|style| Some(style.id.clone())))
            .collect();
        let selected = self.style(section);
        row.set_selected(ids.iter().position(|id| id == &selected).unwrap_or_default() as u32);
        let home = Rc::downgrade(self);
        row.connect_selected_notify(move |row| {
            if let (Some(home), Some(style)) = (home.upgrade(), ids.get(row.selected() as usize)) {
                home.styles.borrow_mut()[slot(section)] = style.clone();
                home.review_bibliography(section, items.clone());
            }
        });
        let group = adw::PreferencesGroup::new();
        group.add(&row);
        self.page.append(&group);
    }

    pub(super) fn review_bibliography(self: &Rc<Self>, section: HomeSection, items: Vec<ItemRef>) {
        if !items.is_empty() {
            self.bibliographies.borrow_mut()[slot(section)] = None;
            self.run_in(
                HomeWork::ReviewBibliography {
                    items,
                    style: self.style(section),
                },
                section,
            );
        }
    }

    pub(super) fn show_bibliography(self: &Rc<Self>, words: &HomeWords, section: HomeSection) {
        let bibliographies = self.bibliographies.borrow();
        let Some(bibliography) = &bibliographies[slot(section)] else {
            return;
        };
        let shown = adw::PreferencesGroup::builder().title(&words.bibliography).build();
        let row = adw::ActionRow::builder()
            .title(&bibliography.text)
            .title_selectable(true)
            .use_markup(false)
            .build();
        if section == HomeSection::Cited {
            shown.set_header_suffix(Some(&self.copy_bibliography(&words.copy_bibliography, section)));
        }
        shown.add(&row);
        self.page.append(&shown);
    }

    pub(super) fn copy_bibliography(self: &Rc<Self>, label: &str, section: HomeSection) -> gtk::Button {
        let copy = button(label, true);
        self.on_click(&copy, move |home| {
            let bibliographies = home.bibliographies.borrow();
            let Some(bibliography) = &bibliographies[slot(section)] else {
                return;
            };
            let content = crate::citation_content(
                &bibliography.text,
                bibliography.html.as_deref(),
                bibliography.rtf.as_deref(),
            );
            let feedback = if home.window.clipboard().set_content(Some(&content)).is_ok() {
                word("picker-native-bibliography-copied")
            } else {
                word("picker-native-request-failed")
            };
            drop(bibliographies);
            home.messages.borrow_mut()[slot(section)] = Some(feedback);
            home.render();
        });
        copy
    }

    pub(super) fn document_tools(
        self: &Rc<Self>,
        model: &HomeModel,
        actions: &gio::SimpleActionGroup,
        group: &adw::PreferencesGroup,
        tools: &HomeDocumentTools,
    ) {
        let words = &model.words;
        let section = HomeSection::ThisDocument;
        if !tools.items.is_empty() || tools.finish.is_some() {
            self.show_style(model, section, tools.items.clone());
        }
        if !tools.exports.is_empty() {
            let path = tools.path.clone();
            let menu = self.export_menu(actions, words, "document", &tools.exports, move |home, export| {
                let (path, format, style) = (path.clone(), export.format, home.style(section));
                home.save(filename(&export.file), move |destination| HomeWork::ExportDocument {
                    path,
                    format,
                    destination,
                    style,
                });
            });
            menu.set_icon_name("view-more-symbolic");
            menu.set_tooltip_text(Some(&words.export_references));
            let row = adw::ActionRow::builder().title(&words.export_references).build();
            row.add_suffix(&menu);
            row.set_activatable_widget(Some(&menu));
            group.add(&row);
        }
        if let Some(file) = &tools.finish {
            let name = filename(file);
            let path = tools.path.clone();
            let finish = self.button_row(&words.finish_document, move |home| {
                let (path, style) = (path.clone(), home.style(section));
                home.save(name.clone(), move |destination| HomeWork::FinishDocument {
                    path,
                    destination,
                    style,
                });
            });
            group.add(&finish);
        }
    }

    pub(super) fn export_references(self: &Rc<Self>, items: Vec<ItemRef>, export: &HomeExport) {
        let (format, style) = (export.format, self.style(HomeSection::Cited));
        self.save(filename(&export.file), move |destination| HomeWork::ExportReferences {
            items,
            format,
            destination,
            style,
        });
    }
}
