use super::*;
use crate::layout_tokens::{SETTINGS_SIDEBAR, SETTINGS_SIDEBAR_BREAKPOINT};

/// Each result points to the live control on its Settings page.
type Target = (Hit, adw::PreferencesPage, String, gtk::Widget);

pub fn layout(
    window: &adw::Window,
    pages: adw::ViewStack,
    targets: Vec<Target>,
    declaration: Rc<Declaration>,
    grants: &gtk::Box,
) -> adw::NavigationSplitView {
    let split = adw::NavigationSplitView::builder()
        .min_sidebar_width(f64::from(SETTINGS_SIDEBAR))
        .max_sidebar_width(f64::from(SETTINGS_SIDEBAR))
        .show_content(true)
        .build();
    let label = word("settings-search");
    let entry = gtk::SearchEntry::builder()
        .placeholder_text(&label)
        .width_chars(12)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(&label)]);
    entry.set_key_capture_widget(Some(&split));
    entry.connect_search_started(|entry| {
        entry.grab_focus();
    });
    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_propagation_phase(gtk::PropagationPhase::Capture);
    shortcuts.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>f"),
        Some(gtk::CallbackAction::new(glib::clone!(
            #[weak]
            entry,
            #[weak]
            split,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| {
                if !split.is_mapped() {
                    return glib::Propagation::Proceed;
                }
                if split.is_collapsed() {
                    split.set_show_content(false);
                }
                entry.grab_focus().into()
            }
        ))),
    ));
    shortcuts.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("Escape"),
        Some(gtk::CallbackAction::new(glib::clone!(
            #[weak]
            entry,
            #[weak]
            split,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| {
                if !entry.is_mapped() || (split.is_collapsed() && split.shows_content()) || entry.text().is_empty() {
                    return glib::Propagation::Proceed;
                }
                // Clear the visible search before Escape closes the window.
                entry.set_text("");
                entry.grab_focus();
                glib::Propagation::Stop
            }
        ))),
    ));
    window.add_controller(shortcuts);
    // GNOME's settings layout: search and the pages in a sidebar, the page beside it.
    let sidebar = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Browse)
        .css_classes(["navigation-sidebar"])
        .build();
    sidebar.update_property(&[gtk::accessible::Property::Label(&word("shortcuts-command-settings"))]);
    let mut names = Vec::new();
    let declared_pages = &declaration.pages;
    for declared in declared_pages {
        let Some(child) = pages.child_by_name(declared.title) else {
            continue;
        };
        let page = pages.page(&child);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
        if let Some(icon) = page.icon_name() {
            line.append(&gtk::Image::from_icon_name(&icon));
        }
        let title = page.title().unwrap_or_default();
        line.append(&gtk::Label::builder().label(title.as_str()).xalign(0.0).build());
        let row = gtk::ListBoxRow::builder().child(&line).build();
        row.update_property(&[gtk::accessible::Property::Label(&title)]);
        sidebar.append(&row);
        names.push(declared.title);
    }
    let names = Rc::new(names);
    let page_title = adw::WindowTitle::new("", "");
    let selection = sidebar.connect_row_selected(glib::clone!(
        #[weak]
        pages,
        #[weak]
        entry,
        #[strong]
        names,
        move |_, row| {
            // Choosing a page leaves the search for it.
            if !entry.text().is_empty() {
                entry.set_text("");
            }
            if let Some(name) = row.and_then(|row| names.get(row.index() as usize)) {
                pages.set_visible_child_name(name);
            }
        }
    ));
    let follow = glib::clone!(
        #[weak]
        sidebar,
        #[weak]
        page_title,
        #[strong]
        names,
        move |pages: &adw::ViewStack| {
            let name = pages.visible_child_name();
            if let Some(index) = names.iter().position(|known| Some(*known) == name.as_deref()) {
                let row = sidebar.row_at_index(index as i32);
                if sidebar.selected_row() != row {
                    // Following a search hit must preserve the query and the exact page.
                    sidebar.block_signal(&selection);
                    sidebar.select_row(row.as_ref());
                    sidebar.unblock_signal(&selection);
                }
            }
            let title = pages
                .visible_child()
                .and_then(|child| pages.page(&child).title())
                .unwrap_or_default();
            page_title.set_title(&title);
        }
    );
    follow(&pages);
    pages.connect_visible_child_notify(follow);
    pages.set_vexpand(true);
    let normal = gtk::Box::new(gtk::Orientation::Vertical, 0);
    normal.append(&pages);

    let results = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .valign(gtk::Align::Start)
        .margin_top(design::GAP_GROUP)
        .margin_bottom(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    results.update_property(&[gtk::accessible::Property::Label(&word("settings-results"))]);
    let empty = gtk::Label::builder().wrap(true).build();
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
    let placeholder = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .margin_top(design::GAP_SECTION)
        .margin_bottom(design::GAP_SECTION)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    placeholder.append(&empty);
    placeholder.append(&clear);
    results.set_placeholder(Some(&placeholder));
    let matches = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .visible(false)
        .child(&results)
        .build();
    let content = gtk::Stack::builder().vexpand(true).build();
    content.add_child(&normal);
    content.add_child(&matches);

    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        results,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gtk::gdk::Key::Down
                && results.is_mapped()
                && let Some(first) = results.row_at_index(0)
            {
                return first.grab_focus().into();
            }
            glib::Propagation::Proceed
        }
    ));
    entry.add_controller(keys);
    entry.connect_stop_search(|entry| entry.set_text(""));
    entry.connect_activate(glib::clone!(
        #[weak]
        results,
        move |_| {
            if let Some(first) = results.row_at_index(0).and_downcast::<adw::ActionRow>() {
                adw::prelude::ActionRowExt::activate(&first);
            }
        }
    ));
    // The library names arrive after Settings opens, sometimes during a search.
    let children = grants.observe_children();
    children.connect_items_changed(glib::clone!(
        #[weak]
        entry,
        move |_, _, _, _| {
            if !entry.text().is_empty() {
                entry.emit_by_name::<()>("changed", &[]);
            }
        }
    ));
    entry.connect_changed(glib::clone!(
        #[strong]
        children,
        #[weak]
        split,
        #[weak]
        pages,
        #[weak]
        matches,
        #[weak]
        results,
        #[weak]
        page_title,
        #[weak]
        empty,
        move |entry| {
            while let Some(row) = results.row_at_index(0) {
                results.remove(&row);
            }
            let query = entry.text();
            let query = query.trim();
            let searching = !query.is_empty();
            if !split.is_collapsed() {
                // A search in progress stays on the sidebar if the window narrows.
                split.set_show_content(!searching);
            }
            if !searching {
                if let Some(page) = pages.visible_child().and_downcast::<adw::PreferencesPage>() {
                    page_title.set_title(&page.title());
                }
                matches.set_visible(false);
                return;
            }
            page_title.set_title(&catalogue::say(None, "settings-matching", &[("value", query)]));
            let no_results = catalogue::text("settings-no-results", None, &[("query", query)]).unwrap_or_default();
            empty.set_text(&no_results);
            let declared = declaration
                .search(query)
                .into_iter()
                .filter_map(|hit| targets.iter().find(|(id, _, _, _)| *id == hit).cloned());
            let mut found: Vec<_> = declared.collect();
            if let Some((hit, page, _, _)) = targets.iter().find(|(id, _, _, _)| id.row == RowId::SearchLibrary)
                && let Some(list) = children.item(0).and_downcast::<gtk::ListBox>()
            {
                let fold = ibis_core::search::normalize;
                let query = fold(query);
                for row in (0..).map_while(|i| list.row_at_index(i).and_downcast::<adw::SwitchRow>()) {
                    let title = row.title().to_string();
                    let label = fold(&title);
                    if query.split_whitespace().all(|word| label.contains(word)) {
                        found.push((*hit, page.clone(), title, row.upcast()));
                    }
                }
            }
            for (_, page, title, row) in found {
                let result = adw::ActionRow::builder()
                    .title(title.as_str())
                    .subtitle(page.title())
                    .use_markup(false)
                    .activatable(true)
                    .build();
                result.connect_activated(glib::clone!(
                    #[weak]
                    entry,
                    #[weak]
                    pages,
                    #[weak]
                    page,
                    #[weak]
                    row,
                    #[weak]
                    split,
                    move |_| {
                        pages.set_visible_child(&page);
                        // In the narrow layout Back returns to the same results.
                        if !split.is_collapsed() {
                            entry.set_text("");
                        }
                        split.set_show_content(true);
                        // A row under More options shows once its expander opens.
                        if let Some(fold) = row
                            .ancestor(adw::ExpanderRow::static_type())
                            .and_downcast::<adw::ExpanderRow>()
                        {
                            fold.set_expanded(true);
                        }
                        let control = row
                            .downcast_ref::<adw::ActionRow>()
                            .and_then(|row| row.activatable_widget());
                        if !control.is_some_and(|widget| widget.grab_focus())
                            && !row.child_focus(gtk::DirectionType::TabForward)
                        {
                            row.set_focusable(true);
                            row.grab_focus();
                        }
                        if let Some(viewport) = row
                            .ancestor(gtk::Viewport::static_type())
                            .and_downcast::<gtk::Viewport>()
                        {
                            // A newly selected page has focus before its first allocation, and
                            // some of its rows arrive a moment later and push this one down.
                            let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
                            row.add_tick_callback(glib::clone!(
                                #[weak]
                                viewport,
                                #[upgrade_or]
                                glib::ControlFlow::Break,
                                move |row, _| {
                                    if !row
                                        .root()
                                        .and_then(|root| root.focus())
                                        .is_some_and(|focus| focus == *row || focus.is_ancestor(row))
                                    {
                                        return glib::ControlFlow::Break;
                                    }
                                    if row.height() == 0 || viewport.height() == 0 {
                                        return glib::ControlFlow::Continue;
                                    }
                                    let shown = row.compute_bounds(&viewport).is_some_and(|bounds| {
                                        bounds.y() >= 0.0 && bounds.y() + bounds.height() <= viewport.height() as f32
                                    });
                                    if !shown {
                                        viewport.scroll_to(row, None);
                                    }
                                    if std::time::Instant::now() < until {
                                        glib::ControlFlow::Continue
                                    } else {
                                        glib::ControlFlow::Break
                                    }
                                }
                            ));
                        }
                    }
                ));
                results.append(&result);
            }
            matches.set_visible(true);
            if let Some(stack) = matches.parent().and_downcast::<gtk::Stack>() {
                stack.set_visible_child(&matches);
            }
        }
    ));

    // Settings opens fresh each time, not on an old search.
    window.connect_hide(glib::clone!(
        #[weak]
        entry,
        move |_| entry.set_text("")
    ));
    let categories = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&sidebar)
        .build();
    let side_body = gtk::Stack::builder().vexpand(true).build();
    side_body.add_child(&categories);
    let side = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
    entry.set_margin_start(design::GAP_GROUP);
    entry.set_margin_end(design::GAP_GROUP);
    entry.set_margin_top(design::GAP_RELATED);
    side.append(&entry);
    side.append(&side_body);
    let side_bar = adw::ToolbarView::new();
    let side_header = adw::HeaderBar::builder().show_end_title_buttons(false).build();
    side_bar.add_top_bar(&side_header);
    side_bar.set_content(Some(&side));
    let title = word("shortcuts-command-settings");
    let side_page = adw::NavigationPage::builder().title(&title).child(&side_bar).build();

    let toolbar = adw::ToolbarView::new();
    let content_header = adw::HeaderBar::builder().title_widget(&page_title).build();
    toolbar.add_top_bar(&content_header);
    toolbar.set_content(Some(&content));
    let content_page = adw::NavigationPage::builder().title(&title).child(&toolbar).build();
    split.set_sidebar(Some(&side_page));
    split.set_content(Some(&content_page));

    // A narrow window shows one pane at a time, as GNOME Settings does.
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        f64::from(SETTINGS_SIDEBAR_BREAKPOINT),
        adw::LengthUnit::Sp,
    ));
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    narrow.add_setter(&side_header, "show-end-title-buttons", Some(&true.to_value()));
    split.connect_collapsed_notify(glib::clone!(
        #[weak]
        entry,
        #[weak]
        side_page,
        #[weak]
        side_body,
        #[weak]
        categories,
        #[weak]
        content,
        #[weak]
        normal,
        #[weak]
        matches,
        move |split| {
            // Move the same results next to the entry when content is on another page.
            let destination = if split.is_collapsed() {
                entry.set_key_capture_widget(Some(&side_page));
                content.set_visible_child(&normal);
                content.remove(&matches);
                &side_body
            } else {
                entry.set_key_capture_widget(Some(split));
                side_body.set_visible_child(&categories);
                side_body.remove(&matches);
                if split.shows_content() && !entry.text().is_empty() {
                    // Keep the selected setting visible when widening from its page.
                    entry.set_text("");
                }
                &content
            };
            destination.add_child(&matches);
            if matches.get_visible() {
                destination.set_visible_child(&matches);
            }
        }
    ));
    window.add_breakpoint(narrow);
    sidebar.connect_row_activated(glib::clone!(
        #[weak]
        split,
        #[weak]
        entry,
        move |_, _| {
            if !entry.text().is_empty() {
                entry.set_text("");
            }
            split.set_show_content(true);
        }
    ));
    split
}
