use super::*;

/// Each result points to the live control on its Settings page.
type Target = (Hit, adw::PreferencesPage, adw::ActionRow);

pub fn layout(
    window: &adw::Window,
    pages: adw::ViewStack,
    targets: Vec<Target>,
    declaration: Rc<Declaration>,
) -> adw::ToolbarView {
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
    shortcuts.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>f"),
        Some(gtk::CallbackAction::new(glib::clone!(
            #[weak]
            entry,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| entry.grab_focus().into()
        ))),
    ));
    window.add_controller(shortcuts);
    let header = adw::HeaderBar::new();
    header.set_title_widget(Some(&entry));
    let switcher = adw::ViewSwitcher::builder().stack(&pages).build();
    pages.set_vexpand(true);
    let normal = gtk::Box::new(gtk::Orientation::Vertical, 0);
    normal.append(&switcher);
    normal.append(&pages);

    let results = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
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
        content,
        #[weak]
        normal,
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
            if query.is_empty() {
                content.set_visible_child(&normal);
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
                    move |_| {
                        pages.set_visible_child(&page);
                        entry.set_text("");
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
            content.set_visible_child(&matches);
        }
    ));

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&content));
    toolbar
}
