//! Shows the engine's answer: the results, the citation and the words around them.

use super::*;

impl Picker {
    /// Scroll by whole rows. GTK's clamp_page can leave half a tall title above the selection.
    pub(super) fn reveal_row(&self, row: &gtk::ListBoxRow) {
        let Some(view) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return;
        };
        let Some(adjustment) = self.results.adjustment() else {
            return;
        };
        let Some(bounds) = row.compute_bounds(&view) else {
            return;
        };
        let end = bounds.y() + bounds.height();
        if adjustment.value() == 0. && bounds.y() >= 0. && end <= view.height() as f32 {
            return;
        }
        let mut top = bounds.y();
        if top > 0. {
            for index in (0..row.index()).rev() {
                let Some(previous) = self.results.row_at_index(index).and_then(|r| r.compute_bounds(&view)) else {
                    break;
                };
                if end - previous.y() > (view.height() + view.margin_bottom()) as f32 {
                    break;
                }
                top = previous.y();
                if top <= 0. {
                    break;
                }
            }
        }
        adjustment.set_value(adjustment.value() + f64::from(top));
    }

    /// The result rows wholly in view, top to bottom: the rows Alt+1 to 9 reach.
    pub(super) fn visible_rows(&self) -> Vec<gtk::ListBoxRow> {
        let Some(view) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return Vec::new();
        };
        let height = view.height() as f32;
        std::iter::successors(self.results.first_child(), |row| row.next_sibling())
            .filter_map(|row| row.downcast::<gtk::ListBoxRow>().ok())
            .filter(|row| row.is_visible() && self.row_id(row).is_some_and(|item| !self.is_command(&item)))
            .filter(|row| {
                row.compute_bounds(&view)
                    .is_some_and(|bounds| bounds.y() >= -1.0 && bounds.y() + bounds.height() <= height + 1.0)
            })
            .collect()
    }

    pub(super) fn row_id(&self, row: &gtk::ListBoxRow) -> Option<ItemRef> {
        if !self.accept_row_input.get() {
            return None;
        }
        self.rows.borrow().get(row.index() as usize).map(|row| row.id.clone())
    }

    /// The row runs a command rather than standing for a reference.
    pub(super) fn is_command(&self, item: &ItemRef) -> bool {
        self.rows
            .borrow()
            .iter()
            .any(|row| row.command.is_some() && row.id == *item)
    }

    /// `selected`: the next key replaces it.
    pub(super) fn apply_reply_query(&self, query: &str, selected: bool) {
        if !self.composing.get() && !self.search_queued() && self.format.reference_query() != query {
            self.format.dismiss();
            self.applying_query.set(true);
            self.search.set_text(query);
            if selected {
                self.select_search();
            } else {
                self.search.set_position(-1);
            }
            self.applying_query.set(false);
        }
    }

    pub(super) fn update_empty_actions(&self) {
        self.empty_actions.set_visible(
            self.sample_button.get_visible()
                || self.choose_library.get_visible()
                || self.empty_others.iter().any(|button| button.get_visible()),
        );
    }

    pub(super) fn show_scopes(self: &Rc<Self>, choices: &[PickerScopeSuggestion]) {
        let focused = self
            .scopes
            .focus_child()
            .and_downcast::<gtk::Button>()
            .and_then(|b| b.label());
        while let Some(child) = self.scopes.first_child() {
            self.scopes.remove(&child);
        }
        let shown = self.revision.get();
        for (index, choice) in choices.iter().enumerate() {
            let button = gtk::Button::with_label(&choice.label);
            button.add_css_class("flat");
            if let Some(label) = button.child().and_downcast::<gtk::Label>() {
                label.set_xalign(0.0);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            }
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| {
                    if !picker.composing.get() {
                        picker.search.grab_focus_without_selecting();
                        picker.enqueue(Input::Edit(PickerIntent::CompleteScope { shown, index }));
                    }
                }
            ));
            self.scopes.append(&button);
            if focused.as_deref() == Some(choice.label.as_str()) {
                button.grab_focus();
            }
        }
        self.scopes.set_visible(!choices.is_empty());
    }

    /// The filters of the search `query`, each with a cross that takes it away.
    pub(super) fn show_filters(self: &Rc<Self>, query: &str, filters: &[PickerFilter]) {
        // The keys go back to the search before the button that has them goes away.
        if self.filters.focus_child().is_some() {
            self.search.grab_focus_without_selecting();
        }
        while let Some(child) = self.filters.first_child() {
            self.filters.remove(&child);
        }
        for filter in filters {
            let name = gtk::Label::new(Some(&filter.label));
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            name.set_max_width_chars(32);
            let content = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_TIGHT);
            content.append(&name);
            content.append(&gtk::Image::from_icon_name("window-close-symbolic"));
            let button = gtk::Button::builder()
                .child(&content)
                .tooltip_text(&filter.remove)
                .build();
            button.update_property(&[gtk::accessible::Property::Label(&filter.remove)]);
            let (query, start) = (query.to_owned(), filter.start);
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| {
                    if !picker.composing.get() {
                        picker.search.grab_focus_without_selecting();
                        picker.enqueue(Input::Edit(PickerIntent::RemoveFilter {
                            query: query.clone(),
                            start,
                        }));
                    }
                }
            ));
            self.filters.append(&button);
        }
        self.filters.set_visible(!filters.is_empty());
    }

    pub(super) fn discard_effect(&self, effect: Option<PickerEffect>) {
        // Forget an unseen opening before another queued Read can replace it.
        if matches!(effect, Some(PickerEffect::Reading { value }) if !value.turned) {
            self.pending
                .borrow_mut()
                .push_front(Input::Edit(PickerIntent::CloseReading {}));
        }
    }

    pub(super) fn present_reply(
        self: &Rc<Self>,
        mut state: PickerState,
        stream: Stream,
        rows_started: Option<Instant>,
    ) {
        if let Some(demo) = crate::demo_window::current() {
            demo.observe(&state);
        }
        self.escape_steps
            .replace(std::mem::take(&mut state.screen.escape_steps));
        self.stay_rules.replace(std::mem::take(&mut state.screen.stay_rules));
        self.keep_open.set(state.screen.keep_open);
        self.pin.set_active(state.screen.keep_open);
        self.pin.set_visible(state.screen.keep_open);
        self.screen_size.set(Some(state.screen.size));
        if let Some(change) = state.announcement.take() {
            self.announce_change(&state.query, change);
        }
        if self.format.reference_query() != state.query {
            self.discard_effect(state.effect.take());
            self.fit_frame();
            self.resume_turns(stream);
            return;
        }

        if self.format.confirm(&state) {
            self.queue_format_read(Input::FormatMenu);
        }
        self.search_prompt.replace(state.screen.search_prompt.clone());
        if self.revision.replace(state.revision) != state.revision {
            preview_window::picker_changed();
        }
        self.show_scopes(state.screen.scope_suggestions.as_deref().unwrap_or_default());
        self.show_filters(&state.query, &state.screen.filters);
        self.show_citation_menu(&state.screen.actions);
        self.row_actions.replace(state.screen.actions.clone());
        self.lookup_sends.replace(state.screen.lookup_sends.take());
        self.row_menu_target.replace(state.screen.row_menu_target.take());
        self.row_menus.replace(std::mem::take(&mut state.screen.row_menus));
        self.pastes
            .set(state.screen.delivery_plan.action == DeliveryAction::Paste);
        let empty = state.screen.empty.as_ref();
        let pressed: Option<gtk::Widget> = (self.search.root())
            .and_then(|root| root.focus())
            .filter(|focus| focus.is_ancestor(&self.empty_card));
        let primary = empty.and_then(|empty| empty.primary.as_ref()).map(|action| action.id);
        let recovery = primary.filter(|_| matches!(state.screen.enter_action, Some(PickerEnterAction::Recovery)));
        if !self.practice.get() {
            // Keep the card's primary first, even when Return belongs to the footer.
            let style = |button: &gtk::Button, action: Option<PickerActionId>| {
                if action.is_some() && action == primary {
                    self.empty_actions.reorder_child_after(button, None::<&gtk::Widget>);
                }
                if action.is_some() && action == recovery {
                    button.add_css_class("suggested-action");
                } else {
                    button.remove_css_class("suggested-action");
                }
            };
            let sample = empty
                .and_then(|empty| empty.primary.as_ref())
                .filter(|primary| primary.id == PickerActionId::Practice);
            self.sample_button.set_visible(sample.is_some());
            if let Some(sample) = sample {
                self.sample_button.set_label(&sample.label);
            }
            let offered: Vec<&PickerAction> = empty
                .into_iter()
                .flat_map(|empty| [empty.primary.as_ref(), empty.secondary.as_ref()])
                .flatten()
                .filter(|action| action.id != PickerActionId::Practice)
                .collect();
            let choose = offered
                .iter()
                .find(|action| matches!(action.id, PickerActionId::ChooseLibrary | PickerActionId::LocateLibrary));
            self.choose_library.set_visible(choose.is_some());
            if let Some(action) = choose {
                self.choose_library.set_label(&action.label);
                self.locating.set(action.id == PickerActionId::LocateLibrary);
                self.choose_library.set_sensitive(action.enabled);
            }
            style(&self.choose_library, choose.map(|action| action.id));
            style(&self.sample_button, sample.map(|action| action.id));
            // The engine's other choices, such as Open Library and Clear Search.
            let mut others = offered
                .iter()
                .copied()
                .filter(|action| choose.is_none_or(|choose| choose.id != action.id));
            for (button, slot) in self.empty_others.iter().zip(&self.empty_other_actions) {
                let other = others.next();
                button.set_visible(other.is_some());
                slot.replace(other.cloned());
                if let Some(action) = other {
                    button.set_label(&action.label);
                    button.set_sensitive(action.enabled);
                }
                style(button, other.map(|action| action.id));
            }
        } else {
            self.choose_library.remove_css_class("suggested-action");
        }
        self.update_empty_actions();
        self.copy_keys.replace(
            action(&state.screen, PickerActionId::Copy)
                .into_iter()
                .flat_map(|copy| &copy.keys)
                .map(Binding::from)
                .collect(),
        );
        self.add_key.replace(state.screen.add_key.as_ref().map(Binding::from));
        // Escape's steps stay with Escape, and the keys in `keys::ACTIONS` are the app's.
        // Every other command a person may give a key runs from that key here.
        let escape = Binding::parse("Escape");
        self.action_keys.replace(
            state
                .screen
                .actions
                .iter()
                .filter(|action| action.enabled)
                .filter(|action| {
                    matches!(
                        action.id,
                        PickerActionId::OpenReference | PickerActionId::FocusFooter | PickerActionId::RowMenu
                    ) || (ibis_engine::keys::rebindable(action.id, ibis_core::destination::System::Linux)
                        && action.id != PickerActionId::Copy
                        && !keys::ACTIONS.iter().any(|(id, _)| *id == action.id))
                })
                .map(|action| {
                    let keys = action
                        .keys
                        .iter()
                        .map(Binding::from)
                        .filter(|key| Some(key) != escape.as_ref())
                        .collect();
                    (action.id, keys)
                })
                .collect(),
        );
        self.submit_keys.replace(
            action(&state.screen, PickerActionId::Deliver)
                .into_iter()
                .flat_map(|deliver| &deliver.keys)
                .map(Binding::from)
                .collect(),
        );
        self.online_result.replace(
            state
                .screen
                .notice
                .as_ref()
                .filter(|notice| matches!(notice.kind, PickerNoticeKind::OnlineResult))
                .filter(|_| action(&state.screen, PickerActionId::CopyOnlineResult).is_some_and(|copy| copy.enabled))
                .map(|notice| {
                    notice
                        .copies
                        .as_ref()
                        .map_or(&notice.text, |copies| &copies.copy_text)
                        .clone()
                }),
        );
        if let Some(review) = state
            .screen
            .addition
            .as_ref()
            .and_then(|addition| addition.review.as_ref())
        {
            let save_on_return = matches!(state.screen.enter_action, Some(PickerEnterAction::ConfirmAddition));
            let cites = state.screen.preview.as_ref().map(|preview| &preview.text);
            let cites = cites.or(state.screen.shown_preview.as_ref().map(|shown| &shown.text));
            self.review_addition(review, cites.map(String::as_str), save_on_return);
        }
        self.show_places(&state.screen);
        // The palette takes the frame: no preview strip or action row beside it.
        self.details_button.set_visible(
            !self.practice.get()
                && state.palette.is_none()
                && !self.format.is_open()
                && (state.screen.preview.is_some()
                    || state.screen.shown_preview.is_some()
                    || state.screen.chosen_label.is_some()),
        );
        let added = state.citation.iter().filter(|entry| entry.added).count();
        self.reference_count.set_visible(added > 1);
        if added > 1 {
            self.reference_count.set_text(&added.to_string());
            self.reference_count.set_tooltip_text(
                catalogue::text("picker-native-reference-count", None, &[("count", &added.to_string())]).as_deref(),
            );
        }
        self.repeat_reference.replace(state.screen.repeat_reference.take());
        self.shelf.replace(state.screen.shelf.take());
        self.peek_target
            .replace(state.screen.peek_target.take().filter(Row::is_reference));
        self.update_citation(state.citation);
        self.offered_forms.replace(state.forms);
        let palette = state.palette.is_some();
        self.palette.replace(state.palette);
        self.update_search_header();
        let notice = state
            .screen
            .notice
            .take()
            .filter(|notice| empty.is_none_or(|empty| empty.title != notice.text));
        let visible = self.search.is_mapped()
            && self.welcome.get().is_none_or(|view| !view.is_visible())
            && self.settings.get().is_none_or(|view| !view.is_visible());
        if let Some(notice) = &notice
            && let Some(prompt) = notice.prompt
            && visible
            && self.shown_notice.get() != Some((notice.opening, prompt))
        {
            self.shown_notice.set(Some((notice.opening, prompt)));
            self.pending
                .borrow_mut()
                .push_back(Input::Ask(Turn::NoticeShown(notice.opening, prompt)));
        }
        self.show_notice_controls(notice.as_ref());
        self.schedule_notice_refresh(notice.as_ref());
        let notice = notice.map(|notice| notice.text);
        let (rows, heads) = section_rows(std::mem::take(&mut state.screen.sections), &state.query);
        let highlight = state.highlight.and_then(|id| rows.iter().position(|row| row.id == id));
        self.accept_row_input.set(false);
        // An added row shows a check, as on the Mac.
        let marked: Vec<(ItemRef, Option<String>)> = self
            .entries
            .borrow()
            .iter()
            .filter(|entry| entry.added)
            .map(|entry| (entry.row.id.clone(), entry.note.clone()))
            .collect();
        let show_type = self.show_item_type.get();
        let results_changed = *self.rows.borrow() != rows
            || *self.section_heads.borrow() != heads
            || *self.marked.borrow() != marked
            || self.shown_item_type.get() != show_type
            || self.shown_practice.get() != self.practice.get();
        if results_changed {
            self.shown_item_type.set(show_type);
            self.shown_practice.set(self.practice.get());
            if palette {
                self.results.add_css_class("ibis-commands");
            } else {
                self.results.remove_css_class("ibis-commands");
            }
            while let Some(row) = self.results.row_at_index(0) {
                self.results.remove(&row);
            }
            self.section_heads.replace(heads);
            for row in &rows {
                if row.command.is_some() {
                    self.results.append(&command_row(row, &self.row_actions.borrow()));
                } else {
                    let mark = marked.iter().find(|(id, _)| *id == row.id);
                    self.results.append(&self.result_row(row, mark, show_type));
                }
            }
            self.rows.replace(rows);
            self.marked.replace(marked);
        }
        let row = highlight.and_then(|index| self.results.row_at_index(index as i32));
        self.results.select_row(row.as_ref());
        if self.peek_enabled.get() {
            self.show_peek();
        }
        self.accept_row_input.set(true);
        if !self.format.is_open() {
            if let Some(row) = &row {
                self.search
                    .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
            } else {
                self.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
            }
        }
        if let Some(row) = row {
            self.reveal_row(&row);
        }

        // The highlighted command’s refusal belongs to this band alone.
        let hint = state
            .reads_as
            .as_deref()
            .filter(|text| Some(*text) != notice.as_deref())
            .or_else(|| state.screen.empty_search_hint.as_ref().map(|hint| hint.text.as_str()));
        if self.hint.text() != hint.unwrap_or_default() {
            self.hint.set_text(hint.unwrap_or_default());
            self.hint.set_visible(hint.is_some());
        }
        if let Some(keys) = &state.screen.empty_search_hint
            && visible
            && self.hint.is_mapped()
            && self.shown_search_hint.get() != Some(keys.opening)
        {
            self.shown_search_hint.set(Some(keys.opening));
            self.pending
                .borrow_mut()
                .push_back(Input::Ask(Turn::NoticeShown(keys.opening, NoticePrompt::FirstKeysTip)));
        }
        self.set_status(notice.as_deref().unwrap_or_default());
        let empty_title = empty.map(|empty| empty.title.as_str());
        let icon = empty.map(|empty| match empty.kind {
            PickerEmptyKind::Loading => "content-loading-symbolic",
            PickerEmptyKind::PracticeOffer | PickerEmptyKind::PracticeSearch => "ibis-quote-symbolic",
            PickerEmptyKind::Missing => "folder-open-symbolic",
            PickerEmptyKind::Unreadable => "dialog-warning-symbolic",
            PickerEmptyKind::NoMatches => "system-search-symbolic",
            PickerEmptyKind::NewLibrary => "folder-open-symbolic",
        });
        self.empty_icon.set_icon_name(icon);
        self.empty_card
            .set_visible(empty_title.is_some_and(|title| !title.is_empty()));
        // A pressed button that goes away, such as Look Up Online, leaves the keys to the search.
        if pressed.is_some_and(|button| !button.is_visible()) {
            self.search.grab_focus_without_selecting();
        }
        self.empty_title.set_text(empty_title.unwrap_or_default());
        self.empty_title.set_visible(empty_title.is_some());
        let detail = state
            .screen
            .empty
            .as_ref()
            .and_then(|empty| empty.detail.as_deref())
            .filter(|detail| notice.as_deref() != Some(*detail));
        // A hint with nothing to press is a line of text, not a card that looks like a button.
        let card = detail.is_some()
            || empty.is_some_and(|empty| empty.primary.is_some() || !matches!(empty.kind, PickerEmptyKind::NewLibrary));
        for class in ["card", "ibis-state-card"] {
            if card {
                self.empty_card.add_css_class(class);
            } else {
                self.empty_card.remove_css_class(class);
            }
        }
        self.empty_icon.set_visible(card);
        self.empty_detail.set_text(detail.unwrap_or_default());
        self.empty_detail.set_visible(detail.is_some());
        self.empty_detail.set_tooltip_text(detail);
        let pending = !self.practice.get() && state.screen.preview_pending;
        // While the engine formats the highlighted row's citation, the last one stays in place.
        // A reviewed addition shows the key it will have.
        let shown = match (&state.screen.preview, &state.screen.shown_preview) {
            (Some(preview), _) => Some((&preview.display, preview.text.as_str())),
            (None, Some(shown)) if !self.practice.get() => Some((&shown.display, shown.text.as_str())),
            _ => None,
        };
        let preview_text = shown.map_or_else(
            || state.screen.chosen_label.as_deref().unwrap_or_default(),
            |(_, text)| text,
        );
        // Italic titles and other styling show as they will paste, as on the Mac.
        match shown.and_then(|(display, text)| display_markup(display, text)) {
            Some(markup) => self.preview.set_markup(&markup),
            None => self.preview.set_text(preview_text),
        }
        let warnings = state.screen.preview.as_ref().map(|preview| {
            preview
                .warnings
                .iter()
                .map(|warning| warning.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        });
        let warnings = warnings.as_deref().unwrap_or_default();
        self.preview
            .set_tooltip_text((!warnings.is_empty()).then_some(warnings));
        let loss = state.screen.left_out.as_deref().unwrap_or_default();
        self.left_out.set_text(loss);
        self.left_out.set_visible(!loss.is_empty());
        let old = state.screen.replaces.as_deref().unwrap_or_default();
        self.replaces.set_text(old);
        self.replaces.set_visible(!old.is_empty());
        let spoken = joined([old, preview_text, loss], " ");
        self.details_button.update_property(&[
            gtk::accessible::Property::Label(&spoken),
            gtk::accessible::Property::Description(warnings),
        ]);
        if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
            for (id, name) in keys::ACTIONS {
                let accels: Vec<String> = action(&state.screen, id)
                    .map(|action| action.keys.iter().filter_map(keys::accelerator).collect())
                    .unwrap_or_default();
                let accels: Vec<&str> = accels.iter().map(String::as_str).collect();
                app.set_accels_for_action(name, &accels);
            }
        }
        let copy = action(&state.screen, PickerActionId::Copy);
        let lookup = state.screen.lookup_line.as_deref();
        self.lookup_line.set_text(lookup.unwrap_or_default());
        if let Some(online) = action(&state.screen, PickerActionId::LookupOnline).filter(|_| lookup.is_some()) {
            self.copy.set_label(&online.short_label);
        } else if let Some(deliver) = action(&state.screen, PickerActionId::Deliver) {
            self.copy.set_label(&deliver.label);
        }
        let ticket = state
            .screen
            .preview
            .clone()
            .filter(|_| copy.is_some_and(|copy| copy.enabled));
        // Return waits for a citation still being formatted, so its button stays.
        let deliverable = ticket.is_some() || pending;
        self.copy.set_sensitive(deliverable || lookup.is_some());
        let bar = !self.practice.get() && state.screen.show_action_row;
        let delivers = deliverable && matches!(state.screen.enter_action, Some(PickerEnterAction::Deliver));
        self.copy.set_visible(bar && (delivers || lookup.is_some()));
        self.details_copy.set_sensitive(copy.is_some_and(|copy| copy.enabled));
        self.footer_shown.set(bar || self.practice.get() && !palette);
        self.update_footer();
        let offered = state.suggestion.as_ref().filter(|_| !self.practice.get());
        self.suggestion.update(offered);
        self.fit_frame();
        self.ticket.replace(ticket);
        self.preview_pending.set(pending);
        if let Some((item, input)) = self.menu_after_preview.take() {
            self.pending.borrow_mut().push_front(Input::ShowRowMenu {
                expected: Some(item),
                input,
            });
        }
        self.stream.set(Some(stream));
        if let Some(effect) = state.effect {
            self.perform_effect(effect, None);
        }
        timing_end("input-to-rows", rows_started);
        self.next();
    }

    pub(super) fn update_footer(&self) {
        self.update_search_tools();
        let in_format = self.format.is_open();
        let in_details = self.details_open.borrow().is_some();
        let practice = self.practice.get();
        self.scopes
            .set_visible(!in_format && !in_details && self.scopes.first_child().is_some());
        self.filters
            .set_visible(!in_format && !in_details && self.filters.first_child().is_some());
        self.lookup_line
            .set_visible(!in_format && !self.lookup_line.text().is_empty());
        self.footer.set_visible(!in_format && self.footer_shown.get());
        self.format.footer.set_visible(in_format);
        self.format.button.set_visible(!in_details && !practice);
        self.commands.set_visible(!in_details && !practice);
        self.add_reference.set_visible(in_details);
        self.details_copy.set_visible(in_details && self.pastes.get());
    }

    fn result_row(
        self: &Rc<Self>,
        row: &Row,
        mark: Option<&(ItemRef, Option<String>)>,
        show_type: bool,
    ) -> gtk::ListBoxRow {
        let icon = show_type.then(|| icons::type_icon(row.kind, row.item_type.as_deref()));
        let (view, trailing) = reference_row(row, mark.and_then(|(_, note)| note.as_deref()), icon, mark.is_some());
        view.set_focusable(false);
        if self.practice.get() || !row.is_reference() {
            return view;
        }
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        check.add_css_class("accent");
        if mark.is_some() {
            let cited = word("picker-native-cited");
            check.set_tooltip_text(Some(&cited));
            check.update_property(&[gtk::accessible::Property::Label(&cited)]);
        } else {
            check.set_opacity(0.0);
            check.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
        trailing.append(&check);
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_TIGHT);
        actions.add_css_class("ibis-row-actions");
        let named = |key| word_with(key, &[("name", &row.title)]);
        let toggle = if mark.is_some() {
            row_action("list-remove-symbolic", &named("picker-remove-named"))
        } else {
            row_action("list-add-symbolic", &named("picker-add-named"))
        };
        toggle.set_focusable(false);
        let item = row.id.clone();
        toggle.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Edit(PickerIntent::Toggle {
                item: item.clone(),
                target: None
            }))
        ));
        let peek = row_action("view-reveal-symbolic", &named("picker-peek-named"));
        peek.set_focusable(false);
        peek.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[weak]
            view,
            move |_| {
                if picker.results.selected_row().as_ref() == Some(&view) {
                    picker.toggle_peek();
                } else {
                    picker.peek_enabled.set(true);
                    picker.results.select_row(Some(&view));
                }
            }
        ));
        actions.append(&toggle);
        actions.append(&peek);
        trailing.append(&actions);
        view
    }
}
