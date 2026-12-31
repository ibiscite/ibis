use super::*;
use crate::layout_tokens::{SETTINGS_SIDEBAR, SETTINGS_SIDEBAR_BREAKPOINT};
use ibis_engine::settings::declaration::{Hit, SearchRequest};

pub(super) struct Sidebar {
    pub split: adw::NavigationSplitView,
    entry: gtk::SearchEntry,
    tabs: gtk::ListBox,
    pages: RefCell<Vec<PageId>>,
    hits: gtk::ListBox,
    empty: gtk::Label,
    open_first: Cell<bool>,
}

impl Sidebar {
    pub fn new(window: &adw::Window, content: &adw::ToolbarView) -> Self {
        let split = adw::NavigationSplitView::builder()
            .min_sidebar_width(f64::from(SETTINGS_SIDEBAR))
            .max_sidebar_width(f64::from(SETTINGS_SIDEBAR))
            .show_content(true)
            .build();
        let title = word("shortcuts-command-settings");
        let entry = gtk::SearchEntry::builder()
            .placeholder_text(word("settings-search"))
            .width_chars(12)
            .margin_start(design::GAP_GROUP)
            .margin_end(design::GAP_GROUP)
            .margin_top(design::GAP_RELATED)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(&word("settings-search"))]);
        entry.set_key_capture_widget(Some(&split));
        entry.connect_search_started(|entry| {
            entry.grab_focus();
        });
        entry.connect_stop_search(|entry| entry.set_text(""));
        let tabs = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["navigation-sidebar"])
            // Tab goes on to the page. Through the rows it would open the last one.
            .tab_behavior(gtk::ListTabBehavior::Item)
            .build();
        tabs.update_property(&[gtk::accessible::Property::Label(&title)]);
        let hits = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["navigation-sidebar"])
            .visible(false)
            .build();
        hits.update_property(&[gtk::accessible::Property::Label(&word("settings-results"))]);
        let empty = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .justify(gtk::Justification::Center)
            .css_classes(["heading"])
            .build();
        let clear = gtk::Button::with_label(&word("settings-clear-query"));
        clear.set_halign(gtk::Align::Center);
        clear.connect_clicked(glib::clone!(
            #[weak]
            entry,
            move |_| {
                entry.set_text("");
                entry.grab_focus();
            }
        ));
        let placeholder = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
        placeholder.add_css_class("ibis-page");
        placeholder.append(&empty);
        placeholder.append(&clear);
        hits.set_placeholder(Some(&placeholder));
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.append(&tabs);
        list.append(&hits);
        let side = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        side.append(&entry);
        side.append(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .child(&list)
                .build(),
        );
        let toolbar = adw::ToolbarView::new();
        let header = adw::HeaderBar::builder().show_end_title_buttons(false).build();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&side));
        split.set_sidebar(Some(&adw::NavigationPage::new(&toolbar, &title)));
        split.set_content(Some(&adw::NavigationPage::new(content, &title)));
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            f64::from(SETTINGS_SIDEBAR_BREAKPOINT),
            adw::LengthUnit::Sp,
        ));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        narrow.add_setter(&header, "show-end-title-buttons", Some(&true.to_value()));
        window.add_breakpoint(narrow);
        Self {
            split,
            entry,
            tabs,
            hits,
            empty,
            open_first: Cell::default(),
            pages: Default::default(),
        }
    }

    pub fn select(&self, pages: Vec<SettingsTab>, open: PageId) {
        let mut ids = self.pages.borrow_mut();
        if !ids.iter().copied().eq(pages.iter().map(|page| page.id)) {
            ids.clear();
            self.tabs.remove_all();
            for page in pages {
                ids.push(page.id);
                let line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
                line.append(&gtk::Image::from_icon_name(&page.symbol));
                // A wrapping label asks for less than its words need, and would break "AI Apps".
                line.append(
                    &gtk::Label::builder()
                        .label(&page.title)
                        .wrap(true)
                        .hexpand(true)
                        .xalign(0.0)
                        .build(),
                );
                let tab = gtk::ListBoxRow::builder().child(&line).build();
                tab.update_property(&[gtk::accessible::Property::Label(&page.title)]);
                self.tabs.append(&tab);
            }
        }
        if let Some(i) = ids.iter().position(|p| *p == open) {
            self.tabs.select_row(self.tabs.row_at_index(i as i32).as_ref());
        }
    }

    // `remove_all` would take the "no results" words away for good.
    fn clear_hits(&self) {
        while let Some(row) = self.hits.row_at_index(0) {
            self.hits.remove(&row);
        }
    }

    fn activate_first(&self) {
        if let Some(first) = self.hits.row_at_index(0).and_downcast::<adw::ActionRow>() {
            self.open_first.set(false);
            adw::prelude::ActionRowExt::activate(&first);
        }
    }
}

#[cfg(test)]
impl Sidebar {
    pub(super) fn focus_search(&self) {
        assert!(self.entry.grab_focus());
    }
}

impl Settings {
    pub(super) fn connect_search(self: &Rc<Self>) {
        let Sidebar { tabs, entry, hits, .. } = &self.sidebar;
        tabs.connect_row_selected(glib::clone!(
            #[weak(rename_to = s)]
            self,
            move |_, row| {
                // On a narrow window selection moves the keyboard highlight.
                // Only activation should replace the sidebar with the page.
                if !s.drawing.get()
                    && !s.sidebar.split.is_collapsed()
                    && let Some(row) = row
                    && let Some(page) = s.sidebar.pages.borrow().get(row.index() as usize)
                {
                    s.open_page(*page);
                }
            }
        ));
        tabs.connect_row_activated(glib::clone!(
            #[weak(rename_to = s)]
            self,
            move |_, row| {
                if s.sidebar.split.is_collapsed()
                    && let Some(page) = s.sidebar.pages.borrow().get(row.index() as usize).copied()
                {
                    s.open_page(page);
                }
                s.sidebar.split.set_show_content(true);
            }
        ));
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = s)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, mods| {
                if s.window.visible_dialog().is_some() {
                    return glib::Propagation::Proceed;
                }
                let side = &s.sidebar;
                if key == gdk::Key::f && mods.contains(gdk::ModifierType::CONTROL_MASK) {
                    if side.split.is_collapsed() {
                        side.split.set_show_content(false);
                    }
                    return side.entry.grab_focus().into();
                }
                if key == gdk::Key::Escape {
                    if !side.entry.text().is_empty() && side.entry.is_mapped() {
                        side.entry.set_text("");
                        side.entry.grab_focus();
                    } else if s.back.is_visible() {
                        s.back.emit_clicked();
                    } else {
                        return glib::Propagation::Proceed;
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.window.add_controller(keys);
        let down = gtk::EventControllerKey::new();
        down.connect_key_pressed(glib::clone!(
            #[weak]
            hits,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key == gdk::Key::Down
                    && hits.is_mapped()
                    && let Some(first) = hits.row_at_index(0)
                {
                    return first.grab_focus().into();
                }
                glib::Propagation::Proceed
            }
        ));
        entry.add_controller(down);
        entry.connect_activate(glib::clone!(
            #[weak(rename_to = s)]
            self,
            move |entry| {
                // Return can precede GTK's search delay or the engine's answer.
                s.sidebar.open_first.set(!entry.text().trim().is_empty());
                s.sidebar.activate_first();
            }
        ));
        entry.connect_changed(glib::clone!(
            #[weak(rename_to = s)]
            self,
            move |entry| {
                let searching = !entry.text().trim().is_empty();
                s.sidebar.open_first.set(false);
                s.sidebar.clear_hits();
                s.sidebar.hits.set_visible(searching);
                s.sidebar.tabs.set_visible(!searching);
                s.sidebar.empty.set_text("");
            }
        ));
        entry.connect_search_changed(glib::clone!(
            #[weak(rename_to = s)]
            self,
            move |entry| {
                let text = entry.text();
                let query = text.trim();
                if query.is_empty() {
                    return;
                }
                let query = query.to_owned();
                glib::spawn_future_local(async move {
                    let _guard = s.turns.lock().await;
                    // Only the words that still stand there are looked for.
                    if s.sidebar.entry.text().trim() != query {
                        return;
                    }
                    let request = SearchRequest { query: query.clone() };
                    let found = s.call(move |stream| stream.request_settings_search(&request)).await;
                    if s.sidebar.entry.text().trim() != query {
                        return;
                    }
                    let open = s.sidebar.open_first.take();
                    match found {
                        Ok(found) => s.show_hits(&query, found.hits),
                        Err(error) => return s.toast.add_toast(adw::Toast::new(&error)),
                    }
                    if open
                        && s.window.is_active()
                        && s.window
                            .root()
                            .and_then(|root| root.focus())
                            .is_some_and(|f| f.is_ancestor(&s.sidebar.entry))
                    {
                        s.sidebar.activate_first();
                    }
                });
            }
        ));
    }

    fn show_hits(self: &Rc<Self>, query: &str, found: Vec<Hit>) {
        self.sidebar
            .empty
            .set_text(&catalogue::say(None, "settings-no-results", &[("query", query)]));
        self.sidebar
            .hits
            .update_property(&[gtk::accessible::Property::Label(&catalogue::say(
                None,
                "settings-matching",
                &[("value", query)],
            ))]);
        self.sidebar.clear_hits();
        let add = |hit: Hit, label: &str, destination: Option<adw::SwitchRow>| {
            let Some(page) = self.declaration.pages.iter().find(|page| page.id == hit.page) else {
                return;
            };
            let result = adw::ActionRow::builder()
                .title(label)
                .subtitle(&self.declaration.words[page.title])
                .use_markup(false)
                .activatable(true)
                .build();
            result.connect_activated(glib::clone!(
                #[weak(rename_to = s)]
                self,
                move |_| {
                    s.sidebar.entry.set_text("");
                    s.submit(
                        Act::Show {
                            page: hit.page,
                            detail: hit.detail.clone(),
                        },
                        Some((hit.row, destination.clone())),
                    );
                }
            ));
            self.sidebar.hits.append(&result);
        };
        for hit in found {
            if let Some(row) = self.row(hit.row).filter(|row| self.supports(row)) {
                add(hit, &self.declaration.words[row.label], None);
            }
        }
        // The engine cannot index GNOME's per-library permission rows.
        if let Some(list) = self.search_grants.group.first_child().and_downcast::<gtk::ListBox>()
            && let Some(page) = self.declaration.pages.iter().find(|p| {
                p.groups
                    .iter()
                    .flat_map(|g| &g.rows)
                    .any(|r| r.id == RowId::SearchLibrary)
            })
        {
            let fold = ibis_core::search::normalize;
            let query = fold(query);
            for row in (0..).map_while(|i| list.row_at_index(i).and_downcast::<adw::SwitchRow>()) {
                let title = row.title();
                let name = fold(&title);
                if query.split_whitespace().all(|part| name.contains(part)) {
                    add(
                        Hit {
                            title: title.to_string(),
                            page: page.id,
                            row: RowId::SearchLibrary,
                            detail: None,
                        },
                        &title,
                        Some(row),
                    );
                }
            }
        }
    }
}
