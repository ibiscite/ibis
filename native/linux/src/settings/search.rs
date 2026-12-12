use super::*;

/// Each result points to the live control on its Settings page.
type Target = (Hit, adw::PreferencesPage, adw::ActionRow);

pub fn layout(
    window: &adw::Window,
    pages: adw::ViewStack,
    targets: Vec<Target>,
    declaration: Rc<Declaration>,
) -> adw::NavigationSplitView {
    let split = adw::NavigationSplitView::builder()
        .min_sidebar_width(200.0)
        .max_sidebar_width(200.0)
        .show_content(true)
        .build();
    let label = word("settings-search");
    let entry = gtk::SearchEntry::builder()
        .placeholder_text(&label)
        .width_chars(24)
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(&label)]);
    entry.set_key_capture_widget(Some(window));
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
                // Clear the visible search before the application's dismiss shortcut.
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
    let names: Rc<RefCell<Vec<String>>> = Rc::default();
    for index in 0..pages.pages().n_items() {
        let Some(page) = pages.pages().item(index).and_downcast::<adw::ViewStackPage>() else {
            continue;
        };
        // A connection's own page opens from its row in Connections, not the sidebar.
        let declared = declaration
            .pages
            .iter()
            .find(|declared| page.name().as_deref() == Some(declared.title));
        if declared.is_some_and(|declared| declared.parent.is_some()) {
            continue;
        }
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        if let Some(icon) = page.icon_name() {
            line.append(&gtk::Image::from_icon_name(&icon));
        }
        let title = page.title().unwrap_or_default();
        line.append(&gtk::Label::builder().label(title.as_str()).xalign(0.0).build());
        let row = gtk::ListBoxRow::builder().child(&line).build();
        row.update_property(&[gtk::accessible::Property::Label(&title)]);
        sidebar.append(&row);
        names
            .borrow_mut()
            .push(page.name().map(String::from).unwrap_or_else(|| {
                let name = format!("page-{index}");
                page.set_name(Some(&name));
                name
            }));
    }
    let page_title = adw::WindowTitle::new("", "");
    // A drilled-in page steps back to the page that opened it.
    let back = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text(word("onboarding-back"))
        .visible(false)
        .build();
    let parents: Vec<(String, String)> = declaration
        .pages
        .iter()
        .filter_map(|page| {
            let parent = declaration.pages.iter().find(|parent| Some(parent.id) == page.parent)?;
            Some((page.title.to_owned(), parent.title.to_owned()))
        })
        .collect();
    let parents = Rc::new(parents);
    back.connect_clicked(glib::clone!(
        #[weak]
        pages,
        #[strong]
        parents,
        move |_| {
            let name = pages.visible_child_name();
            if let Some((_, parent)) = parents
                .iter()
                .find(|(child, _)| Some(child.as_str()) == name.as_deref())
            {
                pages.set_visible_child_name(parent);
            }
        }
    ));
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
            if let Some(name) = row.and_then(|row| names.borrow().get(row.index() as usize).cloned()) {
                pages.set_visible_child_name(&name);
            }
        }
    ));
    let follow = glib::clone!(
        #[weak]
        sidebar,
        #[weak]
        page_title,
        #[weak]
        back,
        #[strong]
        names,
        #[strong]
        parents,
        move |pages: &adw::ViewStack| {
            let mut name = pages.visible_child_name().map(String::from);
            let parent = parents
                .iter()
                .find(|(child, _)| Some(child.as_str()) == name.as_deref())
                .map(|(_, parent)| parent.clone());
            back.set_visible(parent.is_some());
            // A child page keeps its top-level page chosen in the sidebar.
            let mut parent = parent;
            while let Some(above) = parent {
                parent = parents
                    .iter()
                    .find(|(child, _)| *child == above)
                    .map(|(_, up)| up.clone());
                name = Some(above);
            }
            if let Some(index) = names
                .borrow()
                .iter()
                .position(|known| Some(known.as_str()) == name.as_deref())
            {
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
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    results.update_property(&[gtk::accessible::Property::Label(&word("settings-results"))]);
    let empty = gtk::Label::builder().wrap(true).build();
    results.set_placeholder(Some(&empty));
    let matches = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .visible(false)
        .child(&results)
        .build();
    let content = gtk::Stack::builder().vexpand(true).build();
    content.add_child(&normal);
    content.add_child(&matches);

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
    entry.connect_changed(glib::clone!(
        #[weak]
        split,
        #[weak]
        pages,
        #[weak]
        matches,
        #[weak]
        results,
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
                matches.set_visible(false);
                return;
            }
            let no_results = catalogue::text("settings-no-results", None, &[("query", query)]).unwrap_or_default();
            empty.set_text(&no_results);
            for hit in declaration.search(query) {
                let Some((_, page, row)) = targets.iter().find(|(id, _, _)| *id == hit) else {
                    continue;
                };
                let result = adw::ActionRow::builder()
                    .title(row.title())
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
                        if !row.activatable_widget().is_some_and(|widget| widget.grab_focus()) {
                            row.set_focusable(true);
                            row.grab_focus();
                        }
                        if let Some(viewport) = row
                            .ancestor(gtk::Viewport::static_type())
                            .and_downcast::<gtk::Viewport>()
                        {
                            // A newly selected page can have focus before its first allocation.
                            row.add_tick_callback(glib::clone!(
                                #[weak]
                                viewport,
                                #[upgrade_or]
                                glib::ControlFlow::Break,
                                move |row, _| {
                                    if !row.root().and_then(|root| root.focus()).is_some_and(|focus| {
                                        focus == *row.upcast_ref::<gtk::Widget>() || focus.is_ancestor(row)
                                    }) {
                                        return glib::ControlFlow::Break;
                                    }
                                    if row.height() == 0 || viewport.height() == 0 {
                                        return glib::ControlFlow::Continue;
                                    }
                                    viewport.scroll_to(row, None);
                                    glib::ControlFlow::Break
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
    let side = gtk::Box::new(gtk::Orientation::Vertical, 6);
    entry.set_margin_start(12);
    entry.set_margin_end(12);
    entry.set_margin_top(6);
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
    back.update_property(&[gtk::accessible::Property::Label(&word("onboarding-back"))]);
    content_header.pack_start(&back);
    toolbar.add_top_bar(&content_header);
    toolbar.set_content(Some(&content));
    let content_page = adw::NavigationPage::builder().title(&title).child(&toolbar).build();
    split.set_sidebar(Some(&side_page));
    split.set_content(Some(&content_page));

    // A narrow window shows one pane at a time, as GNOME Settings does.
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        680.0,
        adw::LengthUnit::Sp,
    ));
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    narrow.add_setter(&side_header, "show-end-title-buttons", Some(&true.to_value()));
    split.connect_collapsed_notify(glib::clone!(
        #[weak]
        window,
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
                entry.set_key_capture_widget(Some(&window));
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
