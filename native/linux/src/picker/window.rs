//! Builds the picker's window and joins its parts to what they do.

use super::*;

impl Picker {
    pub(super) fn new_window(app: &adw::Application, file: Option<String>) -> PickerWindow {
        let search_label = word("picker-search-label");
        let search = gtk::Entry::builder()
            .placeholder_text(&search_label)
            .hexpand(true)
            .build();
        search.set_max_width_chars(64);
        search.update_property(&[gtk::accessible::Property::Label(&search_label)]);
        search.set_icon_activatable(gtk::EntryIconPosition::Primary, false);
        // The flat bird at the start of Search, as on the Mac and Windows.
        search.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some(icons::SYMBOLIC_NAME));
        search.add_css_class("ibis-search");
        let results = gtk::ListBox::builder()
            .activate_on_single_click(false)
            .focusable(false)
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["navigation-sidebar", "ibis-results"])
            .build();
        results.update_property(&[gtk::accessible::Property::Label(&word("picker-results"))]);
        search.update_relation(&[gtk::accessible::Relation::Controls(&[results.upcast_ref()])]);
        // Search drives keyboard selection, so Tab skips the whole results subtree.
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&results)
            .min_content_height(layout_tokens::PICKER_ROW_MEDIUM as i32)
            .focusable(false)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();

        results.set_adjustment(Some(&scrolled.vadjustment()));

        // The citation as Return delivers it, in two lines at most, and how many references it holds.
        let preview = gtk::Label::builder()
            .wrap(true)
            .lines(2)
            .ellipsize(pango::EllipsizeMode::End)
            .xalign(0.0)
            .hexpand(true)
            .build();
        // How many references the citation holds, a round badge beside the chevron, as on the Mac.
        let reference_count = gtk::Label::builder()
            .valign(gtk::Align::Center)
            .visible(false)
            .css_classes(["caption", "ibis-count"])
            .build();
        // The shelf: the Ibis quote marks, the citation, the count and a chevron, on a libadwaita card that
        // takes clicks, so it reads as something that opens, as the Mac's glass shelf does.
        let quote = gtk::Image::builder()
            .icon_name("ibis-quote-symbolic")
            .pixel_size(design::ICON_LEAD)
            .valign(gtk::Align::Center)
            .css_classes(["ibis-quote"])
            .build();
        quote.set_accessible_role(gtk::AccessibleRole::Presentation);
        let chevron = gtk::Image::builder()
            .icon_name("pan-down-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["dim-label"])
            .build();
        chevron.set_accessible_role(gtk::AccessibleRole::Presentation);
        let shelf = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
        shelf.append(&quote);
        let citation = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        let left_out = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
        let replaces = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .xalign(0.0)
            .visible(false)
            .css_classes(["caption", "dim-label"])
            .build();
        citation.append(&replaces);
        citation.append(&preview);
        citation.append(&left_out);
        shelf.append(&citation);
        shelf.append(&reference_count);
        shelf.append(&chevron);
        let details_button = gtk::Button::builder()
            .child(&shelf)
            .hexpand(true)
            .visible(false)
            .css_classes(["card", "ibis-shelf"])
            .build();
        details_button.set_tooltip_text(Some(&word("picker-citation-details")));
        details_button.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        let status = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
        let empty_title = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .accessible_role(gtk::AccessibleRole::Heading)
            .css_classes(["heading"])
            .build();
        let empty_detail = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .build();
        let scopes = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        scopes.set_visible(false);
        let filters = adw::WrapBox::builder()
            .child_spacing(design::GAP_TIGHT)
            .line_spacing(design::GAP_TIGHT)
            .visible(false)
            .build();
        filters.set_margin_top(design::GAP_RELATED);
        filters.set_margin_bottom(design::GAP_RELATED);
        let hint = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).build();
        let check_document = gtk::Button::builder()
            .label(word("home-check-document"))
            .halign(gtk::Align::Start)
            .visible(false)
            .build();
        let copy = gtk::Button::builder()
            .label(word("picker-native-copy-citation"))
            .sensitive(false)
            .css_classes(["suggested-action"])
            .build();
        let format = format::Selector::new(&search);
        let choose_library = gtk::Button::builder()
            .label(word("picker-choose-library-menu"))
            .visible(false)
            .build();
        let empty_card = gtk::Box::builder()
            .spacing(design::GAP_GROUP)
            .valign(gtk::Align::Start)
            .margin_top(design::GAP_RELATED)
            .margin_bottom(design::GAP_RELATED)
            .css_classes(["card", "ibis-state-card"])
            .visible(false)
            .build();
        let empty_icon = gtk::Image::builder()
            .valign(gtk::Align::Start)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let empty_text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_TIGHT)
            .hexpand(true)
            .build();
        empty_card.append(&empty_icon);
        empty_card.append(&empty_text);
        let sample_button = gtk::Button::builder().visible(false).build();
        // The engine's other ways out, such as Open Library or Clear Search.
        let empty_others = [(); 2].map(|_| gtk::Button::builder().visible(false).build());
        let empty_actions = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .halign(gtk::Align::Start)
            .margin_top(design::GAP_TIGHT)
            .build();
        empty_actions.append(&sample_button);
        empty_actions.append(&choose_library);
        for button in &empty_others {
            empty_actions.append(button);
        }
        empty_text.append(&empty_title);
        empty_text.append(&empty_detail);
        empty_text.append(&empty_actions);
        // What to do next stands together where the results will be, on the results' own edge.
        let empty_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        empty_page.append(&empty_card);
        empty_page.append(&check_document);
        check_document.set_margin_top(design::GAP_RELATED);
        results.set_placeholder(Some(&empty_page));
        let practice_button = gtk::Button::builder()
            .visible(false)
            .valign(gtk::Align::Center)
            .css_classes(["suggested-action"])
            .build();
        let practice_status = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .hexpand(true)
            .visible(false)
            .build();
        // Format leads, with Commands and the primary action together at the trailing edge.
        let delivery = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .css_classes(["ibis-action-row"])
            .build();
        format.button.set_valign(gtk::Align::Center);
        copy.set_valign(gtk::Align::Center);
        copy.set_visible(false);
        let add_reference = gtk::Button::with_label(&word("picker-details-add"));
        add_reference.set_valign(gtk::Align::Center);
        add_reference.set_visible(false);
        let details_copy = gtk::Button::with_label(&word("picker-native-copy"));
        details_copy.set_valign(gtk::Align::Center);
        details_copy.set_visible(false);
        let commands = gtk::Button::builder()
            .label(word("picker-commands"))
            .valign(gtk::Align::Center)
            .build();
        delivery.append(&format.button);
        delivery.append(&add_reference);
        // The gap holds a delivery's receipt, so a receipt never covers the list or moves a control.
        let receipt = Receipt::new();
        receipt.line.set_hexpand(true);
        delivery.append(&receipt.line);
        delivery.append(&practice_status);
        delivery.append(&commands);
        delivery.append(&details_copy);
        delivery.append(&copy);
        delivery.append(&practice_button);

        // Full-width dividers part the bands, as on the Mac: header, list, preview strip, action row.
        // The shelf has its own card inset. Applying the band inset too would indent it twice.
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        let divider = |band: &gtk::Widget| {
            let line = gtk::Separator::new(gtk::Orientation::Horizontal);
            band.bind_property("visible", &line, "visible").sync_create().build();
            line
        };
        for band in [
            scrolled.upcast_ref::<gtk::Widget>(),
            scopes.upcast_ref(),
            filters.upcast_ref(),
            hint.upcast_ref(),
            delivery.upcast_ref(),
        ] {
            band.set_margin_start(crate::layout_tokens::PICKER_INSET as i32);
            band.set_margin_end(crate::layout_tokens::PICKER_INSET as i32);
        }
        hint.set_margin_top(design::GAP_RELATED);
        hint.set_margin_bottom(design::GAP_RELATED);
        let suggestion = suggestion::SuggestionRow::new();
        // Opening the citation shows its references where the results were, under the shelf, so the
        // list opens downward from the citation on every system.
        let details_page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(design::GAP_RELATED)
            .margin_top(design::GAP_RELATED)
            .build();
        let details_header = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let citation_menu = gio::Menu::new();
        let options_label = word("picker-citation-details");
        let citation_options = gtk::MenuButton::builder()
            .menu_model(&citation_menu)
            .icon_name("view-more-symbolic")
            .tooltip_text(&options_label)
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .margin_end(layout_tokens::PICKER_INSET as i32)
            .visible(false)
            .build();
        citation_options.update_property(&[gtk::accessible::Property::Label(&options_label)]);
        let order_status = gtk::Label::builder().visible(false).build();
        let order_button = gtk::Button::builder().visible(false).css_classes(["flat"]).build();
        order_button.set_action_name(Some("citation.keeporder"));
        details_header.append(&citation_options);
        details_page.append(&details_header);
        // On a line of its own, so the citation keeps its width in a narrow picker.
        let order_line = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .margin_start(layout_tokens::PICKER_INSET as i32)
            .margin_end(layout_tokens::PICKER_INSET as i32)
            .build();
        order_line.append(&order_status);
        order_line.append(&order_button);
        order_button
            .bind_property("visible", &order_line, "visible")
            .sync_create()
            .build();
        details_page.append(&order_line);
        let result_stack = gtk::Stack::builder()
            .vexpand(true)
            .vhomogeneous(false)
            .transition_type(gtk::StackTransitionType::None)
            .build();
        let results_page = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        // The compact breakpoint stacks Peek below the list. Even without
        // Peek the scroller must then claim the spare height, not just width.
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        results_page.append(&scrolled);
        let peek_pane = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(280)
            // Three rows leave room for a notice above the footer.
            .min_content_height(3 * layout_tokens::PICKER_ROW_MEDIUM as i32)
            .visible(false)
            .build();
        let separator = gtk::Separator::new(gtk::Orientation::Vertical);
        peek_pane
            .bind_property("visible", &separator, "visible")
            .sync_create()
            .build();
        results_page.append(&separator);
        results_page.append(&peek_pane);
        result_stack.add_named(&results_page, Some("results"));
        result_stack.add_named(&details_page, Some("details"));
        result_stack.add_named(&format.page, Some("format"));
        status.set_hexpand(true);
        let notice_fix = gtk::Button::builder().valign(gtk::Align::Center).visible(false).build();
        let dismiss = word("picker-native-notice-dismiss");
        let notice_dismiss = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(&dismiss)
            .valign(gtk::Align::Center)
            .visible(false)
            .css_classes(["flat", "circular"])
            .build();
        notice_dismiss.update_property(&[gtk::accessible::Property::Label(&dismiss)]);
        let notice_line = gtk::Box::builder()
            .spacing(design::GAP_RELATED)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .margin_top(design::GAP_TIGHT)
            .margin_bottom(design::GAP_TIGHT)
            .build();
        let notice_icon = gtk::Image::builder().visible(false).css_classes(["dim-label"]).build();
        notice_line.append(&notice_icon);
        let notice_body = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
        notice_body.set_valign(gtk::Align::Center);
        notice_body.append(&status);
        let copy_links = gtk::Box::new(gtk::Orientation::Vertical, 0);
        notice_body.append(&copy_links);
        notice_line.append(&notice_body);
        status
            .bind_property("visible", &notice_line, "visible")
            .sync_create()
            .build();
        notice_line.append(&notice_fix);
        notice_line.append(&notice_dismiss);
        let places = adw::WrapBox::builder()
            .child_spacing(design::GAP_RELATED)
            .line_spacing(design::GAP_RELATED)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .margin_top(design::GAP_TIGHT)
            .margin_bottom(design::GAP_TIGHT)
            .visible(false)
            .build();
        use ibis_engine::picker::layout::{PICKER_FOOTER, PickerFooterBand};
        let shelf_home = gtk::Box::new(gtk::Orientation::Vertical, 0);
        shelf_home.append(&details_button);
        let lookup_line = gtk::Label::builder()
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .xalign(0.0)
            .margin_start(crate::layout_tokens::PICKER_INSET as i32)
            .margin_end(crate::layout_tokens::PICKER_INSET as i32)
            .margin_top(design::GAP_TIGHT)
            .margin_bottom(design::GAP_TIGHT)
            .visible(false)
            .build();
        shelf_home.append(&lookup_line);
        content.append(&scopes);
        content.append(&filters);
        content.append(&suggestion.row);
        content.append(&divider(suggestion.row.upcast_ref()));
        content.append(&hint);
        content.append(&result_stack);
        content.append(&places);
        for band in PICKER_FOOTER {
            match band {
                PickerFooterBand::Notice => content.append(&notice_line),
                PickerFooterBand::Citation => content.append(&shelf_home),
                PickerFooterBand::Actions => {
                    content.append(&divider(delivery.upcast_ref()));
                    content.append(&delivery);
                    content.append(&divider(format.footer.upcast_ref()));
                    content.append(&format.footer);
                }
            }
        }
        // Standing state is no notice: the shortcut's status lives in Settings and Welcome.
        let shortcut_status = gtk::Label::builder().visible(false).build();

        let header = adw::HeaderBar::new();
        header.add_css_class("ibis-header");
        // A launcher has only Close, on the side this desktop puts it.
        if let Some(settings) = gtk::Settings::default() {
            settings
                .bind_property("gtk-decoration-layout", &header, "decoration-layout")
                .transform_to(|_, layout: Option<&str>| Some(only_close(layout.unwrap_or_default())))
                .sync_create()
                .build();
        }
        let format_mark = gtk::Label::builder()
            .label("Aa")
            .accessible_role(gtk::AccessibleRole::Presentation)
            .css_classes(["dim-label", "ibis-format-mark"])
            .visible(false)
            .build();
        let search_line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        search_line.append(&format_mark);
        search_line.append(&search);
        let tools = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED);
        search_line.append(&tools);
        let label = word("picker-native-suggest-clipboard");
        let clipboard_tool = gtk::Button::builder()
            .icon_name("edit-paste-symbolic")
            .tooltip_text(&label)
            .css_classes(["flat"])
            .visible(false)
            .focus_on_click(false)
            .build();
        clipboard_tool.update_property(&[gtk::accessible::Property::Label(&label)]);
        tools.append(&clipboard_tool);
        let search_tools = [
            (PickerActionId::SearchFromScreen, "applets-screenshooter-symbolic"),
            (PickerActionId::ChooseLibrary, "folder-open-symbolic"),
        ]
        .map(|(id, icon)| {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .css_classes(["flat"])
                .focus_on_click(false)
                .visible(false)
                .build();
            tools.append(&button);
            (id, button)
        });
        header.set_title_widget(Some(&search_line));
        let keep_open = word(ibis_engine::keys::label_id(PickerActionId::KeepOpen));
        let pin = gtk::ToggleButton::builder()
            .icon_name("view-pin-symbolic")
            .tooltip_text(&keep_open)
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .focus_on_click(false)
            .visible(false)
            .build();
        pin.update_property(&[gtk::accessible::Property::Label(&keep_open)]);
        header.pack_end(&pin);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        // The header's bottom line is the first of the band dividers.
        toolbar.set_top_bar_style(adw::ToolbarStyle::RaisedBorder);
        // Keep Search anchored. Let the body scroll if even the list minimum
        // and wrapped actions together are taller than the work area.
        let body = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&content)
            .build();
        toolbar.set_content(Some(&body));
        // The scrolling body has no natural height. Start at the engine's
        // default until fit_frame applies the saved preset and text scale.
        let initial = ibis_engine::picker::layout::picker_frame(Platform::Linux, PickerSize::default());
        let window = adw::ApplicationWindow::builder()
            .default_width(initial.width as i32)
            .default_height(initial.height as i32)
            .application(app)
            .title(if cfg!(feature = "nightly") {
                "Ibis Nightly"
            } else {
                "Ibis"
            })
            .content(&toolbar)
            .width_request(layout_tokens::PICKER_MIN_WIDTH as i32)
            .height_request(layout_tokens::PICKER_MIN_HEIGHT as i32)
            .build();
        // Tools are duplicates of named Commands. Collapse their container,
        // leaving the live eligibility and focus state of each button alone.
        let compact = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
            adw::BreakpointConditionLengthType::MaxWidth,
            f64::from(layout_tokens::PICKER_COMPACT_DESKTOP_WIDTH),
            adw::LengthUnit::Sp,
        ));
        use ibis_engine::picker::layout::{COLLAPSE_ORDER, CollapseRole};
        for role in COLLAPSE_ORDER {
            match role {
                CollapseRole::Tools => compact.add_setter(&tools, "visible", Some(&false.to_value())),
                CollapseRole::Sample => compact.add_setter(
                    &format.menu,
                    "orientation",
                    Some(&gtk::Orientation::Vertical.to_value()),
                ),
                CollapseRole::Sidebar => {
                    compact.add_setter(
                        &results_page,
                        "orientation",
                        Some(&gtk::Orientation::Vertical.to_value()),
                    );
                    compact.add_setter(
                        &separator,
                        "orientation",
                        Some(&gtk::Orientation::Horizontal.to_value()),
                    );
                }
                // The native scroller already yields only when needed.
                CollapseRole::Content => {}
            }
        }
        window.add_breakpoint(compact);
        let picker = Rc::new(Self {
            clipboard_tool,
            search_tools,
            reading_screen: Cell::new(false),
            escape_steps: RefCell::default(),
            stay_rules: RefCell::default(),
            escape_held: Cell::default(),
            keep_open: Cell::new(false),
            copy_confirmation: RefCell::default(),
            screen_size: Cell::default(),
            outside: Cell::new(0),
            search,
            search_icon: Cell::new(SearchIcon::Bird),
            format_mark,
            search_prompt: RefCell::new(Some(search_label)),
            suggestion,
            results,
            preview,
            left_out,
            replaces,
            lookup_line,
            lookup_sends: RefCell::default(),
            reference_count,
            notice_icon,
            copy_links,
            notice_fix,
            places,
            notice_dismiss,
            pin,
            notice: RefCell::default(),
            notice_timer: RefCell::default(),
            notice_paused: Cell::default(),
            notice_hovered: Cell::default(),
            notice_focused: Cell::default(),
            details_button,
            shelf_chevron: chevron,
            result_stack,
            details_page,
            details_item: RefCell::default(),
            details_header,
            order_status,
            order_button,
            citation_options,
            citation_menu,
            citation_commands: RefCell::default(),
            details_selection: Cell::new(0),
            shelf_home,
            details_open: RefCell::default(),
            details_popover: RefCell::default(),
            references_shown: Cell::new(false),
            shelf: RefCell::default(),
            peek_pane,
            peek: RefCell::default(),
            peek_enabled: Cell::new(false),
            peek_target: RefCell::default(),
            peek_revision: Cell::new(None),
            peek_section: RefCell::default(),
            revision: Cell::new(0),
            text_size: Cell::new(TextSize::Default),
            entries: RefCell::default(),
            details_tab_order: RefCell::default(),
            locators: RefCell::default(),
            forms: RefCell::default(),
            offered_forms: RefCell::default(),
            section_heads: RefCell::default(),
            marked: RefCell::default(),
            pending_speech: RefCell::default(),
            action_keys: RefCell::default(),
            applying_query: Cell::default(),
            used_selection: RefCell::default(),
            composing: Cell::default(),
            practice: Cell::default(),
            welcome_practice: Cell::default(),
            sample_button,
            empty_others,
            empty_other_actions: Default::default(),
            empty_icon,
            empty_card,
            empty_actions,
            undo_offered: Cell::default(),
            locating: Cell::new(false),
            library_file: RefCell::default(),
            practice_button,
            practice_status,
            practice_can_complete: Cell::default(),
            repeat_reference: RefCell::default(),
            delivery: delivery::Delivery::default(),
            pastes: Cell::default(),
            copy_keys: RefCell::default(),
            add_key: RefCell::default(),
            seeded: Cell::default(),
            held_key: Cell::default(),
            deleting: Cell::default(),
            status,
            empty_title,
            empty_detail,
            scopes,
            filters,
            check_document,
            document_path: RefCell::default(),
            document_extensions: RefCell::default(),
            hint,
            commands,
            footer: delivery,
            footer_shown: Cell::new(true),
            add_reference,
            details_copy,
            copy,
            format,
            choose_library,
            frame: Cell::default(),
            list_layout: Cell::default(),
            fitting: Cell::default(),
            receipt,
            shortcut_status,
            declaration: OnceCell::new(),
            settings: OnceCell::new(),
            welcome: OnceCell::new(),
            first_open: RefCell::default(),
            shown_notice: Cell::default(),
            shown_search_hint: Cell::default(),
            told_newer_settings: Cell::default(),
            file: RefCell::new(file),
            editor: RefCell::new(None),
            writer_token: RefCell::new(None),
            editor_delivering: Cell::new(false),
            library_extensions: RefCell::new(Vec::new()),
            manuscript_extensions: RefCell::new(Vec::new()),
            offering_sources: Cell::new(false),
            process: RefCell::new(None),
            stream: Cell::new(None),
            rows: RefCell::new(Vec::new()),
            pending: RefCell::new(VecDeque::new()),
            search_revision: Cell::new(0),
            search_started: Cell::new(None),
            loading: Cell::new(None),
            ticket: RefCell::new(None),
            palette: RefCell::new(None),
            submit_keys: RefCell::new(Vec::new()),
            online_result: RefCell::new(None),
            reviewing_addition: Cell::new(false),
            accept_row_input: Cell::new(false),
            presses: Presses::default(),
            clipboard_changes: Rc::default(),
            input_revision: Cell::default(),
            closed: Cell::new(false),
            row_actions: RefCell::default(),
            row_menu_target: RefCell::default(),
            row_menus: RefCell::default(),
            row_menu_open: Cell::default(),
            preview_pending: Cell::default(),
            menu_after_preview: Cell::default(),
            share: RefCell::default(),
            restarted: Cell::new(false),
            numbers: RefCell::default(),
            numbering: Cell::default(),
            picker_size: Cell::new(PickerSize::default()),
            placement: placement::Placement::default(),
            double_click_sends: Cell::new(true),
            new_connection: Cell::new(false),
            presentation: Cell::new(0),
            show_item_type: Cell::new(true),
            can_suggest_manuscript: Cell::new(false),
            shown_item_type: Cell::new(true),
            shown_practice: Cell::new(false),
        });
        // Wait for GTK to lay the rows out before measuring their edges. Scroll
        // and allocation notifications can arrive together in one frame.
        let adjustment = scrolled.vadjustment();
        adjustment.connect_changed(glib::clone!(
            #[weak]
            picker,
            move |_| picker.queue_fit_rows()
        ));
        adjustment.connect_value_changed(glib::clone!(
            #[weak]
            picker,
            move |_| picker.queue_fit_rows()
        ));
        picker.bind();
        picker.install_keys(app, &window);
        PickerWindow { window, picker }
    }

    pub(crate) fn bind(self: &Rc<Self>) {
        self.results.set_header_func(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |row, _| {
                let heading = picker
                    .section_heads
                    .borrow()
                    .iter()
                    .find(|head| Some(head.index) == usize::try_from(row.index()).ok())
                    .map(|head| {
                        let label = section_header(head.kind, head.title.as_deref(), picker.palette.borrow().is_some());
                        let Some((query, word)) = head.word.clone() else {
                            return label.upcast::<gtk::Widget>();
                        };
                        let line = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
                        label.set_hexpand(true);
                        label.set_ellipsize(pango::EllipsizeMode::End);
                        line.append(&label);
                        line.append(&gtk::Label::new(head.more.as_deref()));
                        let button = gtk::Button::builder().child(&line).css_classes(["flat"]).build();
                        let search = picker.search.clone();
                        button.connect_clicked(move |_| {
                            if search.text().as_str() != query.as_str() {
                                return;
                            }
                            search.set_text(&word);
                            search.grab_focus_without_selecting();
                            search.set_position(-1);
                        });
                        button.upcast()
                    });
                row.set_header(heading.as_ref());
            }
        ));
        self.details_button.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.citation_clicked()
        ));
        self.practice_button.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if picker.practice.get() && !picker.practice_can_complete.get() {
                    // After the practice citation, the bar's next step is your own library.
                    picker.choose_library.emit_clicked();
                } else if picker.practice.get() {
                    picker.submit(None, DeliveryVariant::Primary);
                } else {
                    picker.enqueue(Input::StartPractice);
                }
            }
        ));
        self.sample_button.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if picker.practice.get() {
                    picker.submit(None, DeliveryVariant::Primary);
                } else {
                    picker.enqueue(Input::StartPractice);
                }
            }
        ));
        self.commands.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.toggle_commands(true)
        ));
        let click = gtk::GestureClick::new();
        click.set_button(1);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |gesture, _, _, _| {
                if gesture
                    .current_event_device()
                    .is_some_and(|device| device.source() == gdk::InputSource::Mouse)
                {
                    picker.enqueue(Input::RecordUse(None, true));
                }
            }
        ));
        self.search.add_controller(click);
        let picker = Rc::downgrade(self);
        self.format.connect_select(move |choice| {
            if let Some(picker) = picker.upgrade() {
                picker.enqueue(match choice {
                    format::Choice::Once(Some(id)) => Input::Ask(Turn::UseFormat(id)),
                    format::Choice::Once(None) => Input::Edit(PickerIntent::UseFormat { id: None }),
                    format::Choice::Change(request) => Input::Ask(Turn::ChangeFormat(request)),
                });
            }
        });
        let picker = Rc::downgrade(self);
        self.format.connect_menu(move || {
            if let Some(picker) = picker.upgrade() {
                picker.queue_format_read(Input::FormatMenu);
            }
        });
        // The chooser takes the picker's middle while open; the citation and results return after.
        let picker = Rc::downgrade(self);
        self.format.connect_toggled(move |open, query| {
            let Some(picker) = picker.upgrade() else { return };
            picker.applying_query.set(true);
            if open {
                picker.cancel_delivery();
                picker.close_details();
                picker.close_peek();
                picker.details_button.set_visible(false);
                picker.result_stack.set_visible_child_name("format");
                picker.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
                picker.search.reset_relation(gtk::AccessibleRelation::Controls);
            } else {
                picker.result_stack.set_visible_child_name("results");
                picker
                    .details_button
                    .set_visible(!picker.practice.get() && !picker.preview.text().is_empty());
                picker
                    .search
                    .update_relation(&[gtk::accessible::Relation::Controls(&[picker.results.upcast_ref()])]);
                if let Some(row) = picker.results.selected_row() {
                    picker
                        .search
                        .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
                }
            }
            picker.search.set_text(query);
            picker.applying_query.set(false);
            picker.update_search_header();
            picker.update_footer();
            if picker.search.is_mapped() {
                picker.search.grab_focus_without_selecting();
                picker.search.set_position(-1);
            }
            picker.fit_frame();
        });
        let picker = Rc::downgrade(self);
        self.format.connect_why(move || {
            if let Some(picker) = picker.upgrade() {
                picker.enqueue(Input::WhyFormat);
            }
        });
        self.notice_fix.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.answer_notice()
        ));
        self.notice_dismiss.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.dismiss_notice()
        ));
        let notice_line = self.status.parent().expect("notice line");
        let hover = gtk::EventControllerMotion::new();
        hover.connect_contains_pointer_notify(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |hover| {
                picker.notice_hovered.set(hover.contains_pointer());
                picker.notice_interaction();
            }
        ));
        notice_line.add_controller(hover);
        let focus = gtk::EventControllerFocus::new();
        focus.connect_contains_focus_notify(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |focus| {
                picker.notice_focused.set(focus.contains_focus());
                picker.notice_interaction();
            }
        ));
        notice_line.add_controller(focus);
        // Pressing the pin turns Keep Window Open off again.
        self.pin.connect_toggled(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |pin| {
                if !pin.is_active() && picker.keep_open.get() {
                    picker.enqueue(Input::Edit(PickerIntent::SetKeepOpen { on: false }));
                    picker.search.grab_focus_without_selecting();
                }
            }
        ));
        self.clipboard_tool.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                let opening = picker.presentation.get();
                let input = picker.input_revision.get();
                let weak = Rc::downgrade(&picker);
                let clipboard = picker.search.clipboard();
                glib::spawn_future_local(async move {
                    let text = if clipboard.formats().contains_type(gdk::FileList::static_type()) {
                        let files = clipboard
                            .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                            .await
                            .ok()
                            .and_then(|value| value.get::<gdk::FileList>().ok())
                            .map_or_else(Vec::new, |list| list.files());
                        match files.as_slice() {
                            [file] if !file.is_native() => Some(file.uri().to_string()),
                            [file] => file.path().and_then(|path| path.into_os_string().into_string().ok()),
                            _ => None,
                        }
                    } else {
                        clipboard
                            .read_text_future()
                            .await
                            .ok()
                            .flatten()
                            .map(|text| text.to_string())
                    }
                    .filter(|text| text.len() <= 2048)
                    .unwrap_or_default();
                    if let Some(picker) = weak.upgrade()
                        && picker.presentation.get() == opening
                        && picker.input_revision.get() == input
                    {
                        picker.enqueue(Input::Edit(PickerIntent::Suggest {
                            source: PickerSuggestionKind::Clipboard,
                            text,
                        }));
                    }
                });
            }
        ));
        self.suggestion.dismiss.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Edit(PickerIntent::DismissSuggestion))
        ));
        self.suggestion.cite.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                let intent = if picker.suggestion.document.get() {
                    PickerIntent::UseDocumentLibrary {
                        shown: picker.revision.get(),
                    }
                } else {
                    PickerIntent::CiteSuggestion {
                        offer: picker.suggestion.offer.get(),
                    }
                };
                picker.enqueue(Input::Edit(intent));
            }
        ));
        self.choose_library.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if picker.welcome_practice.get()
                    && let Some(view) = picker.welcome.get()
                {
                    picker.end_welcome_practice();
                    view.use_library();
                    picker.next();
                } else {
                    picker.open_chooser(picker.locating.get());
                }
            }
        ));
        self.add_reference.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                picker.close_details();
            }
        ));
        self.details_copy.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.submit(None, DeliveryVariant::Copy)
        ));
        for (command, button) in &self.search_tools {
            let command = *command;
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| picker.run_command(command)
            ));
        }
        self.search
            .set_icon_activatable(gtk::EntryIconPosition::Secondary, true);
        self.search.connect_icon_press(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, position| {
                if position == gtk::EntryIconPosition::Secondary {
                    picker.run_command(PickerActionId::ClearSearch);
                }
            }
        ));
        self.search.connect_changed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.update_search_tools()
        ));
        let changes = Rc::clone(&self.clipboard_changes);
        self.search
            .clipboard()
            .connect_changed(move |_| changes.set(changes.get().wrapping_add(1)));
        for (index, button) in self.empty_others.iter().enumerate() {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| {
                    let action = picker.empty_other_actions[index].borrow().clone();
                    if let Some(action) = action {
                        if let Some(PickerIntent::Type { query }) = action.intent.as_deref() {
                            picker.search.set_text(query);
                        } else {
                            picker.run_command(action.id);
                        }
                    }
                }
            ));
        }
        self.search.connect_changed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if !picker.format.is_open() {
                    picker.show_scopes(&[]);
                }
                if !picker.applying_query.get() {
                    picker.search_changed();
                }
            }
        ));
        // Let the entry finish its own input method before it emits activation.
        self.search.connect_activate(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                if picker.format.is_open() {
                    picker.format.use_once();
                    return;
                }
                picker.submit(None, DeliveryVariant::Primary);
            }
        ));
        self.copy.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.press(None, DeliveryVariant::Primary, picker.lookup_line.is_visible())
        ));
        if let Some(view) = self.results.adjustment() {
            view.connect_value_changed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| picker.refresh_numbers()
            ));
            view.connect_changed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| picker.refresh_numbers()
            ));
        }
        self.results.connect_row_selected(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(item) = row.and_then(|row| picker.row_id(row)) {
                    picker.enqueue(Input::Edit(PickerIntent::Highlight { item }));
                }
            }
        ));
        self.results.connect_row_activated(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(item) = picker.row_id(row)
                    && (picker.double_click_sends.get() || picker.is_command(&item))
                {
                    if picker.practice.get() {
                        picker.enqueue(Input::Edit(PickerIntent::Highlight { item: item.clone() }));
                    }
                    picker.submit(Some(item), DeliveryVariant::Primary);
                }
            }
        ));

        // Drag the whole shelf or one result row.
        for (widget, row_only) in [
            (self.details_button.upcast_ref::<gtk::Widget>(), false),
            (self.results.upcast_ref(), true),
        ] {
            let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
            drag.connect_prepare(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                #[upgrade_or]
                None,
                move |_, _, y| {
                    let item = if row_only {
                        let row = picker.results.row_at_y(y as i32)?;
                        Some(picker.row_id(&row).filter(|id| !picker.is_command(id))?)
                    } else {
                        None
                    };
                    picker.drag_content(item)
                }
            ));
            widget.add_controller(drag);
        }

        let secondary = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        secondary.connect_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |gesture, _, _, y| {
                if let Some(row) = picker.results.row_at_y(y as i32) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    picker.open_row_menu(&row);
                }
            }
        ));
        self.results.add_controller(secondary);
        // After Add the target can be on the shelf with no result row.
        let shelf_menu = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        shelf_menu.connect_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |gesture, _, _, _| {
                if picker.results.selected_row().is_none() && picker.row_menu_target.borrow().is_some() {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    picker.run_command(PickerActionId::RowMenu);
                }
            }
        ));
        self.details_button.add_controller(shelf_menu);
        // Touch has no right button: press and hold opens the same row menu, as GNOME apps do.
        let hold = gtk::GestureLongPress::builder().touch_only(true).build();
        hold.connect_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |gesture, _, y| {
                if let Some(row) = picker.results.row_at_y(y as i32) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    picker.open_row_menu(&row);
                }
            }
        ));
        self.results.add_controller(hold);
        // A finger hovers over nothing: after a tap every row shows its buttons, until the mouse is back.
        let tap = gtk::GestureClick::builder()
            .touch_only(true)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        tap.connect_pressed(glib::clone!(
            #[weak(rename_to = results)]
            self.results,
            move |_, _, _, _| results.add_css_class("ibis-touched")
        ));
        self.results.add_controller(tap);
        let mouse = gtk::EventControllerMotion::new();
        mouse.connect_motion(glib::clone!(
            #[weak(rename_to = results)]
            self.results,
            move |motion, _, _| {
                let device = motion.current_event_device();
                if device.is_some_and(|device| device.source() == gdk::InputSource::Mouse) {
                    results.remove_css_class("ibis-touched");
                }
            }
        ));
        self.results.add_controller(mouse);

        // GTK keeps the composing text out of the entry's text, so only committed text searches.
        // Its keys go to the input method too: Return picks a candidate, arrows move through them.
        if let Some(text) = self.search.delegate().and_downcast::<gtk::Text>() {
            text.connect_preedit_changed(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_, preedit| {
                    if !preedit.is_empty() && !picker.composing.get() {
                        picker.advance_input();
                    }
                    picker.composing.set(!preedit.is_empty());
                }
            ));
        }
        let pressed = gtk::EventControllerKey::new();
        pressed.set_propagation_phase(gtk::PropagationPhase::Capture);
        pressed.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, code, modifiers| {
                if picker.row_menu_open.get() {
                    return glib::Propagation::Proceed;
                }
                let key = keys::latin(key, code, modifiers);
                if picker.format.is_open() {
                    if picker.composing.get() {
                        return glib::Propagation::Proceed;
                    }
                    let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                    if picker
                        .action_keys
                        .borrow()
                        .iter()
                        .any(|(id, binding)| *id == PickerActionId::Format && keys::matches(binding, key, modifiers))
                    {
                        picker.format.dismiss();
                        return glib::Propagation::Stop;
                    }
                    if modifiers.is_empty() && picker.format.move_choice(key) {
                        return glib::Propagation::Stop;
                    }
                    return glib::Propagation::Proceed;
                }
                if modifiers & gtk::accelerator_get_default_mod_mask() == gdk::ModifierType::CONTROL_MASK
                    && key == gdk::Key::a
                {
                    picker.seeded.set(false);
                }
                // The opened citation's list and editor take plain keys, as its popover did; Ctrl and
                // Alt commands still run, as on the Mac.
                if picker.details_open.borrow().is_some()
                    && !(modifiers & gtk::accelerator_get_default_mod_mask())
                        .intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK)
                    && !picker.adds(key, modifiers & gtk::accelerator_get_default_mod_mask())
                {
                    return glib::Propagation::Proceed;
                }
                if picker.composing.get() {
                    if matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                        picker.held_key.set(Some(code));
                    }
                    return glib::Propagation::Proceed;
                }
                if picker.held_key.get() == Some(code) {
                    return glib::Propagation::Stop;
                }
                let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
                // Holding Alt alone, as the Mac holds Command, shows which Alt+number delivers each row.
                // Any other key, such as the number itself, ends the wait.
                picker.hold_numbers(modifiers.is_empty() && matches!(key, gdk::Key::Alt_L | gdk::Key::Alt_R));
                if modifiers.is_empty() && picker.scope_key(key) {
                    return glib::Propagation::Stop;
                }
                if picker.adds(key, modifiers) {
                    picker.held_key.set(Some(code));
                    picker.add_found();
                    return glib::Propagation::Stop;
                }
                if modifiers.is_empty() && key == gdk::Key::Tab && picker.focus_bars(gtk::DirectionType::TabForward) {
                    return glib::Propagation::Stop;
                }
                if modifiers.is_empty()
                    && key == gdk::Key::Tab
                    && picker.format.button.is_mapped()
                    && picker.format.button.grab_focus()
                {
                    return glib::Propagation::Stop;
                }
                if keys::matches(&picker.copy_keys.borrow(), key, modifiers) {
                    if picker.search.selection_bounds().is_some() && !picker.seeded.get() {
                        return glib::Propagation::Proceed;
                    }
                    picker.held_key.set(Some(code));
                    picker.copy_shown();
                    return glib::Propagation::Stop;
                }
                let command = picker
                    .action_keys
                    .borrow()
                    .iter()
                    .find(|(id, keys)| keys::matches_command(*id, keys, key, modifiers))
                    .map(|(command, _)| *command);
                if let Some(command) = command {
                    // The menu takes the key release. Its own open flag guards repeats.
                    if command != PickerActionId::RowMenu
                        && !picker
                            .row_actions
                            .borrow()
                            .iter()
                            .any(|a| a.id == command && a.may_repeat)
                    {
                        picker.held_key.set(Some(code));
                    }
                    picker.run_command(command);
                    return glib::Propagation::Stop;
                }
                if modifiers.is_empty() && matches!(key, gdk::Key::Return | gdk::Key::KP_Enter) {
                    picker.held_key.set(Some(code));
                    return glib::Propagation::Proceed;
                }
                if keys::matches(&picker.submit_keys.borrow(), key, modifiers) {
                    picker.held_key.set(Some(code));
                    picker.submit(None, DeliveryVariant::Primary);
                    return glib::Propagation::Stop;
                }
                // Alt+1 to 9 deliver that visible row, as Command+number does on the Mac.
                if modifiers == gdk::ModifierType::ALT_MASK
                    && let Some(number) = key.to_unicode().and_then(|typed| typed.to_digit(10)).filter(|n| *n > 0)
                {
                    if picker.quick_pick(number as usize) {
                        picker.held_key.set(Some(code));
                    }
                    return glib::Propagation::Stop;
                }
                if !modifiers.is_empty() {
                    return glib::Propagation::Proceed;
                }
                if key == gdk::Key::BackSpace {
                    if !picker.search.text().is_empty() {
                        picker.deleting.set(true);
                    } else if !picker.deleting.get() && picker.entries.borrow().iter().any(|entry| entry.added) {
                        picker.enqueue(Input::Edit(PickerIntent::Backspace {
                            shown: picker.revision.get(),
                        }));
                        picker.held_key.set(Some(code));
                        return glib::Propagation::Stop;
                    }
                    return glib::Propagation::Proceed;
                }
                let step = match key {
                    gdk::Key::Up => -1,
                    gdk::Key::Down => 1,
                    _ => return glib::Propagation::Proceed,
                };
                picker.enqueue(Input::Edit(PickerIntent::Move {
                    step,
                    shown: Some(picker.revision.get()),
                }));
                glib::Propagation::Stop
            }
        ));
        pressed.connect_key_released(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, key, code, _| {
                if matches!(key, gdk::Key::Alt_L | gdk::Key::Alt_R) {
                    picker.hold_numbers(false);
                }
                if key == gdk::Key::BackSpace {
                    picker.deleting.set(false);
                }
                if picker.held_key.get() == Some(code) {
                    picker.held_key.set(None);
                }
            }
        ));
        self.search.add_controller(pressed);
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| {
                // The details take the rest of a press that opened them.
                if picker.details_open.borrow().is_none() {
                    picker.held_key.set(None);
                }
                picker.hold_numbers(false);
                picker.deleting.set(false);
            }
        ));
        self.search.add_controller(focus);
        self.details_keys();
    }

    /// Selects the search so that typing replaces it. Copy does not take it for the person's own.
    pub(super) fn select_search(&self) {
        self.search.select_region(0, -1);
        self.seeded.set(true);
    }

    pub(super) fn restore_search_focus(&self) -> bool {
        if self.search.is_mapped()
            && !self.search.has_focus()
            && self.search.is_sensitive()
            && self
                .search
                .root()
                .and_downcast::<gtk::Window>()
                .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
                .is_some_and(|focus| focus != self.search && !focus.is_ancestor(&self.search))
        {
            return self.search.grab_focus_without_selecting();
        }
        false
    }

    pub(super) fn update_search_header(&self) {
        let in_format = self.format.is_open();
        let label = self.search_prompt.borrow();
        let format_label = word("palette-search-formats");
        let prompt = if in_format {
            Some(format_label.as_str())
        } else {
            label.as_deref()
        };
        self.search.set_visible(prompt.is_some());
        self.format_mark.set_visible(in_format);
        self.search.set_placeholder_text(prompt);
        if let Some(prompt) = prompt {
            self.search.update_property(&[gtk::accessible::Property::Label(prompt)]);
        }
        self.update_search_icon();
    }

    fn update_search_icon(&self) {
        let icon = match self.search_icon.get() {
            SearchIcon::Bird => Some(icons::SYMBOLIC_NAME),
            SearchIcon::Magnifier => Some("system-search-symbolic"),
            SearchIcon::None => None,
        };
        self.search
            .set_icon_from_icon_name(gtk::EntryIconPosition::Primary, icon.filter(|_| !self.format.is_open()));
    }

    pub(super) fn owns_focus(&self) -> bool {
        gtk::Window::list_toplevels()
            .iter()
            .filter_map(|widget| widget.downcast_ref::<gtk::Window>())
            .any(|window| window.is_visible() && window.is_active())
    }

    pub(super) fn stays_on_click_away(&self) -> bool {
        self.stay_rules.borrow().iter().any(|rule| match rule {
            PickerStayRule::KeepOpen => self.keep_open.get(),
            PickerStayRule::ReviewingAddition => self.reviewing_addition.get(),
            PickerStayRule::ReadingScreen => self.reading_screen.get(),
            PickerStayRule::ChooserOpen => self.outside.get() > 0,
            // A transient dialog may still be waiting for focus on Wayland.
            PickerStayRule::OwnWindowActive => gtk::Window::list_toplevels()
                .iter()
                .filter_map(|widget| widget.downcast_ref::<gtk::Window>())
                .any(|window| {
                    window.is_visible()
                        && window.is_modal()
                        && window.transient_for() == self.search.root().and_downcast::<gtk::Window>()
                }),
        })
    }

    pub(super) fn reopen_pinned(self: &Rc<Self>) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        // Map without requesting activation or recapturing the writing app.
        if let Some(surface) = window.surface().and_downcast::<gdk4_x11::X11Surface>() {
            surface.set_user_time(0);
        }
        window.set_visible(true);
        self.enqueue(Input::Edit(PickerIntent::RefreshNotice {}));
    }

    pub(super) fn set_document(&self, path: Option<String>) {
        let label = match path.as_deref().and_then(|path| std::path::Path::new(path).file_name()) {
            Some(name) => word_with("picker-native-check-document", &[("name", &name.to_string_lossy())]),
            None => word("home-check-document"),
        };
        self.document_path.replace(path);
        self.check_document.set_label(&label);
        if let Some(text) = self.check_document.child().and_downcast::<gtk::Label>() {
            text.set_single_line_mode(true);
            text.set_ellipsize(pango::EllipsizeMode::Middle);
        }
        self.update_search_tools();
    }

    pub(super) fn update_search_tools(&self) {
        let typed = !self.search.text().is_empty();
        let clear = word("picker-clear-search");
        self.search.set_icon_from_icon_name(
            gtk::EntryIconPosition::Secondary,
            typed.then_some("edit-clear-symbolic"),
        );
        self.search
            .set_icon_tooltip_text(gtk::EntryIconPosition::Secondary, typed.then_some(&clear));
        let empty = !typed
            && self.search.get_visible()
            && !self.format.is_open()
            && !self.practice.get()
            && self.palette.borrow().is_none();
        self.check_document.set_visible(
            empty
                && self.details_open.borrow().is_none()
                && self.editor.borrow().is_none()
                && self.search.is_sensitive()
                && !self.document_extensions.borrow().is_empty(),
        );
        let actions = self.row_actions.borrow();
        self.clipboard_tool
            .set_visible(empty && self.editor.borrow().is_none() && self.search.is_sensitive());
        for (id, tool) in &self.search_tools {
            let action = actions.iter().find(|action| action.id == *id && action.enabled);
            tool.set_visible(empty && action.is_some());
            if let Some(action) = action {
                tool.set_tooltip_text(Some(&action.description));
                tool.update_property(&[gtk::accessible::Property::Label(&action.accessible_name)]);
            }
        }
    }

    fn queue_fit_rows(self: &Rc<Self>) {
        if !self.fitting.replace(true) {
            glib::idle_add_local_once(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move || {
                    picker.fitting.set(false);
                    picker.fit_rows();
                }
            ));
        }
    }

    fn fit_rows(&self) {
        let Some(view) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return;
        };
        if !view.is_mapped() {
            return;
        }
        let available = view.height() + view.margin_bottom();
        // A resize or reflow can hide the selection. Ordinary scrolling
        // must still be free to take it off screen.
        let layout = (available, self.results.height());
        if self.list_layout.replace(layout) != layout
            && let Some(row) = self.results.selected_row()
        {
            self.reveal_row(&row);
        }
        let offset = self.results.adjustment().map_or(0, |a| a.value().round() as i32);
        // Measured in the list, which scrolling does not move. The offset is ahead of the rows' places in the view.
        let bounds = |i| self.results.row_at_index(i)?.compute_bounds(&self.results);
        // Its own padding stands above the first row.
        let above = self.results.compute_bounds(&self.results).map_or(0., |list| -list.y()) as i32;
        let end = |i| bounds(i).map(|r| (r.y() + r.height()).ceil() as i32);
        let first = self.results.row_at_y(offset).map_or(0, |row| row.index());
        let bottom = (first..)
            .map_while(|i| Some(end(i)? + above - offset))
            .take_while(|&y| y <= available)
            .last()
            .unwrap_or_default();
        // Leave spare pixels below the viewport, outside the scrolling list.
        let margin = if bottom > 0 && self.results.height() > available {
            available - bottom
        } else {
            0
        };
        if view.margin_bottom() != margin {
            view.set_margin_bottom(margin);
        }
    }

    /// The preset and text scale determine the opening size. A longer
    /// list takes the space between Search and the footer and scrolls.
    pub(super) fn fit_frame(&self) {
        let Some(window) = self.search.root().and_downcast::<adw::ApplicationWindow>() else {
            return;
        };
        let preset = self.screen_size.get().unwrap_or_else(|| self.picker_size.get());
        let frame =
            ibis_engine::picker::layout::picker_frame(ibis_engine::settings::declaration::Platform::Linux, preset);
        // The same em as the row heights, including Ibis and desktop text
        // preferences. Never shrink the preset for smaller type.
        let scale = window
            .pango_context()
            .font_description()
            .filter(|font| font.is_size_absolute())
            .map_or(1., |font| {
                f64::from(font.size()) / f64::from(pango::SCALE * design::ROW_TITLE_TEXT)
            });
        let height = (f64::from(frame.height) * scale.max(1.)).round() as i32;
        let size = (frame.width as i32, height);
        if self.frame.replace(Some(size)) != Some(size) {
            // The compositor can constrain the initial request before mapping.
            let monitor = window.surface().and_then(|s| s.display().monitor_at_surface(&s));
            let height = monitor.map_or(height, |monitor| height.min(monitor.geometry().height()));
            window.set_default_size(size.0, height);
        }
    }

    pub(super) fn apply_picker_preferences(&self, size: PickerSize, icon: SearchIcon, double_click_sends: bool) {
        self.picker_size.set(size);
        self.double_click_sends.set(double_click_sends);
        self.search_icon.set(icon);
        self.update_search_icon();
    }

    /// Appearance, accent, row density and text size, as Settings saves them.
    pub(super) fn apply_look(
        self: &Rc<Self>,
        appearance: Appearance,
        accent: Accent,
        density: Density,
        size: TextSize,
    ) {
        icons::use_look(appearance, accent);
        self.text_size.set(size);
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        apply_result_style(&self.results, &window, density, size);
        self.fit_frame();
    }

    pub(super) fn set_status(&self, text: &str) {
        if self.status.text() != text {
            self.status.set_text(text);
        }
        self.status.set_visible(!text.is_empty());
        let current = self.notice.borrow();
        self.copy_links.set_visible(
            current
                .as_ref()
                .is_some_and(|notice| notice.text == text && notice.copies.is_some()),
        );
    }
}
