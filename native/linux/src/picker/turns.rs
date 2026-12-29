//! Asks the engine one thing at a time, in order, and acts on its answer.

use super::*;

/// What the engine cannot see about this app and system: versions, never library data.
fn shell_facts(shortcut_registered: bool) -> ShellFacts {
    use ibis_core::contract::diagnostics::{ShellSystem, Token};
    let os_version = [glib::os_info("ID"), glib::os_info("VERSION_ID")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("-");
    ShellFacts {
        system: ShellSystem::Linux,
        app_version: Token::new(ibis_core::VERSION),
        app_build: Token::new(ibis_engine::about::BUILD_COMMIT.unwrap_or("unknown")),
        os_version: Token::new(if os_version.is_empty() { "unknown" } else { &os_version }),
        last_connection_error: None,
        paste_permission: None,
        secure_input: None,
        shortcut_registered: Some(shortcut_registered),
        updates: None,
        deliveries: Vec::new(),
    }
}

impl Picker {
    pub(super) fn resume_turns(self: &Rc<Self>, stream: Stream) {
        self.stream.set(Some(stream));
        self.next();
    }

    /// The key for copying, with nothing of the person's selected where they type: text they
    /// marked elsewhere in the picker, else the citation.
    pub(super) fn copy_shown(self: &Rc<Self>) {
        fn selected(widget: &gtk::Widget) -> Option<String> {
            if let Some(label) = widget.downcast_ref::<gtk::Label>()
                && let Some((start, end)) = label.selection_bounds()
            {
                let (start, end) = (start.min(end) as usize, start.max(end) as usize);
                return Some(label.text().chars().skip(start).take(end - start).collect());
            }
            std::iter::successors(widget.first_child(), gtk::Widget::next_sibling)
                .filter(gtk::Widget::is_mapped)
                .find_map(|child| selected(&child))
        }
        match self.search.root().and_then(|root| selected(root.upcast_ref())) {
            Some(text) => self.search.clipboard().set_text(&text),
            None => self.submit(None, DeliveryVariant::Copy),
        }
    }

    /// Text selected in the writing app becomes the query, as on the Mac and Windows: the desktop's
    /// primary selection, when it is short, new since the last open, and nothing was typed first.
    /// It stays selected, so typing replaces it.
    pub(super) fn seed_from_selection(self: &Rc<Self>) {
        let selection = self.search.display().primary_clipboard();
        if selection.is_local() {
            return;
        }
        let typed = self.search.text();
        let opening = self.presentation.get();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            async move {
                let Ok(Some(text)) = selection.read_text_future().await else {
                    return;
                };
                // The system keeps an old selection long after it was made.
                if opening != picker.presentation.get()
                    || picker.search.text() != typed
                    || picker.used_selection.borrow().as_deref() == Some(text.as_str())
                {
                    return;
                }
                picker.used_selection.replace(Some(text.to_string()));
                picker.enqueue(Input::Edit(PickerIntent::Selected { text: text.into() }));
            }
        ));
    }

    pub(crate) fn search_changed(self: &Rc<Self>) {
        if self.format.is_open() {
            self.format.search_changed();
            return;
        }
        self.search_for(PickerIntent::Type {
            query: self.search.text().to_string(),
        });
    }

    pub(super) fn search_after_delivery(self: &Rc<Self>, submitted: u64, clear: bool) {
        if self.search_revision.get() != submitted {
            return;
        }
        if clear {
            self.search.set_text("");
        } else {
            // Replaying Type would undo removals or add a match to a restored citation.
            self.pending
                .borrow_mut()
                .push_front(Input::Ask(Turn::Recover(String::new())));
        }
    }

    /// The engine clears the search, or only the words typed in Commands.
    pub(super) fn clear_search(self: &Rc<Self>) {
        if self.format.is_open() || self.practice.get() {
            self.search.set_text("");
        } else {
            self.applying_query.set(true);
            self.search.set_text("");
            self.applying_query.set(false);
            self.search_for(PickerIntent::ClearSearch);
        }
        self.search.grab_focus_without_selecting();
    }

    pub(super) fn search_for(self: &Rc<Self>, intent: PickerIntent) {
        self.cancel_speech();
        self.search_revision.set(self.search_revision.get().wrapping_add(1));
        self.search_started.set(timing_start());
        self.accept_row_input.set(false);
        self.hide_peek();
        self.peek_target.take();
        self.ticket.take();
        self.palette.take();
        self.online_result.take();
        self.preview.set_text("");
        self.lookup_sends.take();
        self.lookup_line.set_text("");
        self.lookup_line.set_visible(false);
        self.details_button.set_visible(false);
        self.copy.set_sensitive(false);
        self.enqueue(Input::Edit(intent));
    }

    pub(super) fn enqueue(self: &Rc<Self>, input: Input) {
        // Another library starts with an empty Search. What is typed from here on is a search in it.
        if matches!(
            input,
            Input::Ask(Turn::ChooseLibrary(_) | Turn::ChooseZotero | Turn::RestoreNightly | Turn::UndoReset(_))
        ) {
            self.search.set_text("");
        }
        match &input {
            Input::Edit(intent) if !intent.is_passive() => self.advance_input(),
            Input::Command(_)
            | Input::Ask(Turn::UseFormat(_) | Turn::ChangeFormat(_))
            | Input::CopyOnlineResult
            | Input::Reload
            | Input::StartPractice
            | Input::WelcomePractice => self.advance_input(),
            _ => {}
        }
        let mut pending = self.pending.borrow_mut();
        if matches!(input, Input::Ask(Turn::ReadSettings))
            && pending
                .iter()
                .any(|input| matches!(input, Input::Ask(Turn::ReadSettings)))
        {
            return;
        }
        if matches!(input, Input::LibraryChanged(_)) {
            pending.retain(|input| !matches!(input, Input::LibraryChanged(_)));
        }
        if let (Input::Edit(next), Some(Input::Edit(prior))) = (&input, pending.back_mut())
            && next.replaces_adjacent(prior)
        {
            pending.pop_back();
        }
        pending.push_back(input);
        drop(pending);
        self.next();
    }

    pub(super) fn drag_content(self: &Rc<Self>, item: Option<ItemRef>) -> Option<gdk::ContentProvider> {
        if self.practice.get()
            || self.palette.borrow().is_some()
            || self.editor.borrow().is_some()
            || !self.pending.borrow().is_empty()
            || (item.is_none() && self.ticket.borrow().is_none())
        {
            return None;
        }
        // DragSource needs the available types during prepare. Use the current
        // connection only when it is between turns.
        let mut stream = self.stream.take()?;
        let result = stream.request_picker_drag(&PickerDragRequest {
            revision: self.revision.get(),
            item,
        });
        match result {
            Ok(payload) => {
                self.stream.set(Some(stream));
                Some(citation_content(
                    &payload.text,
                    payload.html.as_deref(),
                    payload.rtf.as_deref(),
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                self.stream.set(Some(stream));
                None
            }
            Err(_) => {
                self.connection_lost(false);
                None
            }
        }
    }

    pub(super) fn queue_format_read(self: &Rc<Self>, input: Input) {
        let mut pending = self.pending.borrow_mut();
        if !pending
            .iter()
            .any(|queued| std::mem::discriminant(queued) == std::mem::discriminant(&input))
        {
            pending.push_back(input);
        }
        drop(pending);
        self.next();
    }

    /// The engine knows what each screen showed. It decides whether this
    /// delivers, now or once the library is read.
    pub(super) fn submit(self: &Rc<Self>, clicked: Option<ItemRef>, variant: DeliveryVariant) {
        let run_action =
            variant == DeliveryVariant::Primary && clicked.as_ref().is_none_or(|item| self.is_command(item));
        self.press(clicked, variant, run_action);
    }

    pub(crate) fn press(self: &Rc<Self>, clicked: Option<ItemRef>, variant: DeliveryVariant, run_action: bool) {
        self.press_on(self.revision.get(), clicked, variant, run_action);
    }

    /// A press on the screen with this revision, which a dialog can outlast.
    pub(crate) fn press_on(
        self: &Rc<Self>,
        shown: u64,
        clicked: Option<ItemRef>,
        variant: DeliveryVariant,
        run_action: bool,
    ) {
        if self.composing.get() {
            return;
        }
        if clicked.is_some() {
            self.advance_input();
        }
        let press = self.begin_press();
        self.enqueue(Input::Press(
            press,
            PickerIntent::Enter {
                press: Some(press.id),
                shown: Some(shown),
                variant,
                copy: false,
                seen: None,
                clicked,
                page: None,
                run_action,
            },
        ));
    }

    fn take_delivery(&self, state: &mut PickerState) {
        if let Some(press) = state.deliver.take()
            && let Some(attempt) = self.presses.answer(press.press)
        {
            self.pending
                .borrow_mut()
                .push_front(Input::Deliver(attempt, Box::new(press)));
        }
    }

    pub(crate) fn next(self: &Rc<Self>) {
        let Some(stream) = self.stream.take() else {
            return;
        };
        loop {
            let input = self.pending.borrow_mut().pop_front();
            let Some(input) = input else {
                self.stream.set(Some(stream));
                return;
            };
            let mut attempt = None;
            let mut editing = None;
            let turn = match input {
                Input::Open(_) | Input::Reload | Input::ReopenLibrary => Turn::Open {
                    foreground_document: self.delivery.focus.take_document(),
                    writer_token: self.writer_token.borrow().clone(),
                    editor: match input {
                        Input::Open(ref editor) => editor.clone(),
                        _ => self.editor.borrow().clone(),
                    },
                    file: self.file.borrow().clone(),
                    reload: matches!(input, Input::Reload),
                    summoned: matches!(input, Input::Open(_)),
                    paste_ready: self.paste_ready(),
                    app: self.delivery.focus.app(),
                },
                Input::Worker(change) => {
                    use ibis_core::contract::events::Event;
                    if let Event::Picker { state } = change.event {
                        if change.revision > self.revision.get()
                            && !self.practice.get()
                            && let Some(state) = std::sync::Arc::into_inner(state)
                        {
                            self.present_reply(state, stream, None);
                            return;
                        }
                        continue;
                    }
                    if change.revision == self.revision.get() && !self.practice.get() {
                        match change.event {
                            Event::Peek { item, peek, .. }
                                if self.search.is_mapped() && self.peek.borrow().as_ref() == Some(&item) =>
                            {
                                self.show_peek_text(&peek)
                            }
                            // With no library, the manuscript card can be the first way to choose one.
                            Event::Suggestion { suggestion }
                                if self.search.text().is_empty()
                                    && (self.search.is_mapped() || self.choose_library.is_mapped()) =>
                            {
                                self.suggestion.update(suggestion.as_ref());
                                self.fit_frame();
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                Input::LibraryChanged(opened) => {
                    if self.loading.get() != Some(opened.revision) || self.practice.get() {
                        continue;
                    }
                    self.opened(opened, None, false, false, true, stream);
                    return;
                }
                Input::PreviewTurn(id, method, params, answer) => {
                    if self.process.borrow().as_ref().map(Process::id) != Some(id) {
                        continue;
                    }
                    let picker = Rc::downgrade(self);
                    glib::spawn_future_local(async move {
                        let exchange = gio::spawn_blocking(move || {
                            let mut stream = stream;
                            let reply = stream.preview_turn(method, params);
                            (stream, reply)
                        })
                        .await;
                        if let Ok((stream, reply)) = exchange {
                            let _ = answer.send(reply);
                            if let Some(picker) = picker.upgrade() {
                                picker.resume_turns(stream);
                            }
                        }
                    });
                    return;
                }
                Input::Ask(turn) => turn,
                Input::CopyRecent(press, copy) => {
                    attempt = Some(press);
                    Turn::CopyRecent(copy, self.file.borrow().clone())
                }
                Input::RecordUse(_, _) if self.practice.get() => continue,
                Input::RecordUse(action, mouse) => Turn::InputUsed(action, mouse),
                Input::StartPractice | Input::WelcomePractice => {
                    let welcome = matches!(input, Input::WelcomePractice);
                    if self.practice.get() || (!welcome && !self.sample_button.is_visible()) {
                        continue;
                    }
                    let request = if welcome {
                        let Some(request) = self.welcome.get().and_then(|view| view.practice_request()) else {
                            continue;
                        };
                        request
                    } else {
                        ibis_core::contract::picker::PickerPracticeOpenRequest {
                            language: catalogue::language(),
                            words: None,
                            output: None,
                        }
                    };
                    self.close_peek();
                    self.cancel_speech();
                    self.practice.set(true);
                    self.update_search_tools();
                    self.practice_can_complete.set(false);
                    self.welcome_practice.set(welcome);
                    self.sample_button.set_visible(false);
                    self.applying_query.set(true);
                    self.search.set_text("");
                    self.applying_query.set(false);
                    Turn::PracticeOpen(request)
                }
                Input::EditReference { target, in_context } => {
                    let index = target.index;
                    let popover = in_context && target.occurrence.is_some();
                    if !self.entries.borrow().iter().any(|entry| entry.edit_target == target) {
                        continue;
                    }
                    let Some(ticket) = self.ticket.borrow().as_ref().map(|preview| PickerFormsRequest {
                        ticket: preview.ticket.clone(),
                        content_hash: preview.content_hash.clone(),
                        item: index,
                    }) else {
                        self.open_editor(&target, popover, None);
                        continue;
                    };
                    editing = Some((target, popover));
                    Turn::Forms(ticket)
                }
                Input::Command(command) => match command {
                    PickerActionId::Page => {
                        let focused = self.focused_citation();
                        if focused.is_none() && self.close_details() {
                            continue;
                        }
                        if let Some(target) = focused.or_else(|| {
                            self.row_actions
                                .borrow()
                                .iter()
                                .find(|action| action.id == command)
                                .and_then(|action| action.edit_target.clone())
                        }) {
                            self.pending.borrow_mut().push_front(Input::EditReference {
                                target,
                                in_context: false,
                            });
                        }
                        continue;
                    }
                    _ => {
                        let actions = self.row_actions.borrow();
                        let Some(intent) = actions
                            .iter()
                            .find(|action| action.id == command)
                            .and_then(commands::late_intent)
                        else {
                            continue;
                        };
                        Turn::Edit(intent)
                    }
                },
                Input::ShowRowMenu { expected, input } => {
                    if self.input_revision.get() == input
                        && self.accept_row_input.get()
                        && self.palette.borrow().is_none()
                        && !self.practice.get()
                        && let Some(item) = self.row_menu_target.borrow().as_ref()
                        && expected.as_ref().is_none_or(|id| id == item)
                    {
                        // Highlight can return the rows first. The citation that follows
                        // advances the revision and would invalidate a menu opened now.
                        if self.preview_pending.get() {
                            self.menu_after_preview.set(Some((item.clone(), input)));
                        } else {
                            self.show_row_menu(item);
                        }
                    }
                    continue;
                }
                Input::Edit(PickerIntent::Add { .. }) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Add)
                }
                Input::Edit(PickerIntent::Type { query }) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Type { query })
                }
                Input::Edit(PickerIntent::Move { step, .. }) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Move { step })
                }
                Input::Edit(PickerIntent::Highlight { item }) if self.practice.get() => {
                    Turn::Practice(PickerPracticeRequest::Highlight { item })
                }
                Input::Edit(PickerIntent::Type { query }) => Turn::Search(query),
                Input::Edit(PickerIntent::Move { step, shown }) => Turn::Move(step, shown),
                Input::Edit(PickerIntent::Highlight { item }) => Turn::Highlight(item),
                Input::Edit(intent) => Turn::Edit(intent),
                Input::FormatMenu => {
                    let Some((generation, request)) = self.format.menu_request() else {
                        continue;
                    };
                    Turn::FormatMenu(generation, request)
                }
                Input::FormatPreview => {
                    let Some((generation, request)) = self.format.preview_request() else {
                        continue;
                    };
                    Turn::FormatPreview(generation, request)
                }
                Input::WhyFormat => {
                    let Some(request) = self.format.why_request() else {
                        continue;
                    };
                    Turn::WhyFormat(request)
                }
                Input::Peek(item, revision) => {
                    if self.peek.borrow().as_ref() != Some(&item) || self.revision.get() != revision {
                        continue;
                    }
                    Turn::Peek(PickerPeekRequest {
                        revision,
                        item,
                        include_pdf: None,
                    })
                }
                Input::Diagnostics(shortcut) => Turn::Diagnostics(shell_facts(shortcut)),
                Input::CopyOnlineResult => {
                    self.copy_online_result();
                    continue;
                }
                Input::Return => {
                    self.submit(None, DeliveryVariant::Primary);
                    continue;
                }
                Input::Press(press, _) if !self.presses.current(press, None) => continue,
                Input::Press(..) if self.practice.get() => {
                    if !self.practice_can_complete.get() {
                        continue;
                    }
                    Turn::Practice(PickerPracticeRequest::Complete)
                }
                Input::Press(press, intent) => {
                    attempt = Some(press);
                    Turn::Edit(intent)
                }
                Input::Deliver(answer, press) => {
                    if !self.presses.current(answer, None) {
                        continue;
                    }
                    attempt = Some(answer);
                    let refusal = (!self.paste_ready()).then_some(CopyReason::PasteUnavailable);
                    if let Some(words) = press.waiting.clone() {
                        self.say_waiting(words);
                    }
                    Turn::Deliver(press, glib::uuid_string_random().replace('-', ""), refusal)
                }
            };
            self.request_timed(turn, stream, attempt, editing);
            return;
        }
    }

    pub(crate) fn opened(
        self: &Rc<Self>,
        mut opened: Box<PickerOpenResult>,
        saved: Option<Box<SettingsResult>>,
        summoning: bool,
        choosing_library: bool,
        completing: bool,
        stream: Stream,
    ) {
        let picker = self;
        if !completing {
            picker.cancel_speech();
        }
        picker.practice.set(false);
        picker.practice_status.set_visible(false);
        picker.practice_button.set_visible(false);
        picker
            .delivery
            .enabled
            .set(opened.tray_paste.as_ref().is_some_and(|paste| paste.enabled));
        picker.placement.preference.set(Some(opened.picker_placement));
        picker.apply_picker_preferences(opened.picker_size, opened.search_icon, opened.double_click_sends);
        picker.apply_look(opened.appearance, opened.accent, opened.density, opened.text_size);
        picker.show_item_type.set(opened.show_item_type);
        let loading = opened
            .libraries
            .first()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Loading);
        picker.loading.set(loading.then_some(opened.revision));
        // The tray keeps what it showed until the library is read.
        if !loading {
            tray::opened(opened.tray_library, opened.tray_paste);
            picker.update_paste_access();
        }
        picker
            .library_file
            .replace(opened.libraries.first().and_then(|library| library.file.clone()));
        picker.restarted.set(false);
        let new_connection = picker.new_connection.replace(false);
        let needs_library = !loading
            && opened
                .libraries
                .first()
                .is_none_or(|library| library.condition != PickerLibraryCondition::Ready);
        let chosen = saved.is_some();
        if let Some(saved) = saved {
            picker.file.take();
            picker.pending.borrow_mut().retain(|input| {
                matches!(
                    input,
                    Input::LibraryChanged(_)
                        | Input::Ask(
                            Turn::ReadSettings
                                | Turn::ResyncChanges
                                | Turn::ChangeSettings(_)
                                | Turn::OpenSettingsFile
                                | Turn::UndoReset(_)
                                | Turn::PauseAi(_)
                        )
                        | Input::Edit(PickerIntent::Type { .. })
                )
            });
            picker.settings_saved(&saved);
            // Welcome's choices follow the library in use.
            if picker.welcome.get().is_some_and(|view| view.is_visible()) {
                picker.enqueue(Input::Ask(Turn::Discover));
            }
        }
        let _ = picker
            .search
            .activate_action("app.library-changed", Some(&(completing || chosen).to_variant()));
        picker.search.set_sensitive(true);
        picker.library_extensions.replace(opened.library_extensions);
        picker.document_extensions.replace(opened.document_extensions);
        picker.manuscript_extensions.replace(opened.manuscript_extensions);
        picker.details_tab_order.replace(opened.details_tab_order);
        picker.locators.replace(opened.locators);
        picker.forms.replace(opened.forms);
        picker.format.dismiss();
        picker.choose_library.set_visible(needs_library);
        picker.choose_library.set_sensitive(true);
        let focus_picker = picker.settings.get().is_none_or(|view| !view.is_visible())
            && picker.welcome.get().is_none_or(|view| !view.is_visible())
            && (needs_library || choosing_library || summoning);
        // A warm engine decides what an opening resumes, an old search or none.
        // A new connection lost the search, so it is sent again. Text typed
        // while it opened is the person's and is sent after.
        if summoning && !picker.search_queued() && picker.search.text() != opened.state.query {
            if new_connection {
                picker.search_changed();
            } else if opened.state.query_set {
                picker.apply_reply_query(&opened.state.query, opened.state.query_selected);
            }
        }
        if let Some(first_open) = picker.first_open.take() {
            first_open(opened.first_run);
        }
        picker.take_delivery(&mut opened.state);
        if completing && picker.revision.get() > opened.state.revision {
            picker.resume_turns(stream);
        } else {
            picker.present_reply(opened.state, stream, None);
        }
        if focus_picker {
            if picker.search.is_mapped() {
                picker.search.grab_focus_without_selecting();
            } else if picker.choose_library.is_mapped() {
                picker.choose_library.grab_focus();
            }
        }
    }

    pub(super) fn search_queued(&self) -> bool {
        self.pending
            .borrow()
            .iter()
            .any(|input| matches!(input, Input::Edit(PickerIntent::Type { .. })))
    }

    pub(crate) fn request(self: &Rc<Self>, turn: Turn, stream: Stream) {
        self.request_timed(turn, stream, None, None);
    }

    fn request_timed(
        self: &Rc<Self>,
        turn: Turn,
        mut stream: Stream,
        attempt: Option<Press>,
        editing: Option<(PickerEditTarget, bool)>,
    ) {
        let submitted_query = self.format.reference_query();
        let submitted_revision = attempt.map_or_else(|| self.search_revision.get(), |press| press.search);
        let input_revision = self.input_revision.get();
        let rows_started = if matches!(turn, Turn::Search(_)) && !self.search_queued() {
            self.search_started.get()
        } else {
            None
        };
        let summoning = matches!(turn, Turn::Open { summoned: true, .. });
        let reopening = matches!(
            turn,
            Turn::Open {
                summoned: false,
                reload: false,
                ..
            }
        ) && !self.new_connection.get();
        let opening_editor = match &turn {
            Turn::Open { editor, .. } => editor.clone(),
            _ => None,
        };
        let choosing_library = matches!(
            turn,
            Turn::ChooseLibrary(_) | Turn::ChooseZotero | Turn::StartLibrary(_) | Turn::RestoreNightly
        );
        let opening_practice = matches!(turn, Turn::PracticeOpen(_));
        let resolving_enter = matches!(turn, Turn::Edit(PickerIntent::Enter { .. }));
        let picking = matches!(&turn, Turn::Search(_) | Turn::Move(..) | Turn::Highlight(_))
            || matches!(&turn, Turn::Edit(intent) if !intent.is_passive());
        let discovering = matches!(turn, Turn::Discover);
        let reading_settings = discovering || matches!(turn, Turn::ReadSettings | Turn::ResyncChanges);
        let copying_recent = matches!(turn, Turn::CopyRecent(..));
        let updating_unpaywall_email = matches!(turn, Turn::ChangeSettings(Change::SetUnpaywallEmail { .. }));
        let clearing_history = matches!(turn, Turn::ChangeSettings(Change::ClearHistory {}));
        let reading_format = matches!(
            turn,
            Turn::FormatMenu(..) | Turn::FormatPreview(..) | Turn::WhyFormat(_)
        );
        let finishing = matches!(&turn, Turn::ChangeSettings(Change::FinishWelcome { .. }));
        let delivering = match &turn {
            Turn::Deliver(_, id, _) => Some((id.clone(), stream.session.clone())),
            _ => None,
        };
        let changing_preference = matches!(
            turn,
            Turn::ChangeSettings(_) | Turn::OpenSettingsFile | Turn::UndoReset(_)
        );
        let presentation = self.presentation.get();
        if !choosing_library
            && !reading_settings
            && !changing_preference
            && !reading_format
            && !matches!(turn, Turn::Peek(_))
            && editing.is_none()
        {
            self.ticket.take();
            self.copy.set_sensitive(false);
        }
        let picker = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let started = Instant::now();
            let reply = gio::spawn_blocking(move || {
                let reply = stream.turn(turn);
                (stream, reply)
            })
            .await;
            let Some(picker) = picker.upgrade().filter(|picker| !picker.closed.get()) else {
                return;
            };
            let Ok((mut stream, reply)) = reply else {
                picker.connection_lost(summoning);
                return;
            };
            let current = || {
                picker.presentation.get() == presentation
                    && !picker.closed.get()
                    && attempt.is_some_and(|press| picker.presses.current(press, None))
                    && (copying_recent || picker.owns_focus())
            };
            let can_copy = || {
                current()
                    && attempt.is_some_and(|press| picker.presses.current(press, Some(picker.clipboard_changes.get())))
            };
            let reply = match reply {
                Ok(Reply::Copy(grant, id)) if grant.authorize_send && current() => {
                    let Ok((returned, reply)) = gio::spawn_blocking(move || {
                        let grant = stream.authorize_send();
                        (stream, grant)
                    })
                    .await
                    else {
                        picker.connection_lost(false);
                        return;
                    };
                    stream = returned;
                    reply.map(|grant| Reply::Copy(grant, id))
                }
                other => other,
            };
            // No grant came, but the engine may already have sent the citation into an app.
            if let Some((id, session)) = delivering
                && let Err(error) = &reply
                && error.kind() != io::ErrorKind::InvalidInput
                && let Ok(id) = DeliveryId::try_from(id)
                && let Ok(Some(receipt)) = engine::system_call(move |stream| stream.lookup(id, session)).await
            {
                if picker.closed.get() {
                    return;
                }
                if picker.presentation.get() != presentation {
                    if receipt.say_outside || !receipt.keep_draft {
                        notify("delivery", &receipt.text);
                    }
                } else if receipt.keep_draft {
                    picker.receipt.show(&receipt.text, false);
                } else if let Some(window) = picker.search.root().and_downcast::<gtk::Window>() {
                    picker.search.set_text("");
                    picker.hide();
                    window.set_visible(false);
                    if receipt.say_outside {
                        notify("delivery", &receipt.text);
                    }
                }
                picker.connection_lost(false);
                return;
            }
            if finishing && let Some(view) = picker.welcome.get() {
                match &reply {
                    Ok(Reply::Settings(_)) => view.finish_reply(Ok(())),
                    Err(error) => view.finish_reply(Err(&error.to_string())),
                    _ => view.finish_reply(Err(&word("picker-native-request-failed"))),
                }
            }
            match reply {
                Ok(Reply::Copy(grant, delivery)) => {
                    use ibis_core::contract::picker::DeliveryAck;

                    timing_end("return-to-grant", attempt.and_then(|press| press.started));
                    let to_editor = grant.editor.is_some();
                    let reopen = grant.reopen;
                    picker.editor_delivering.set(to_editor);
                    let pasting = grant.plan.action == DeliveryAction::Paste;
                    let text = grant.text;
                    // The engine decided whether this is still a paste. What the person copied since
                    // Return is never replaced.
                    let saved = if pasting
                        && grant.give_back
                        && !grant.authorize_send
                        && !to_editor
                        && picker.delivery.enabled.get()
                        && can_copy()
                    {
                        crate::give_back::Saved::capture(
                            &picker.search.clipboard(),
                            &picker.delivery,
                            &text,
                            started + Duration::from_millis(PASTE_DEADLINE_MS),
                            can_copy,
                        )
                        .await
                    } else {
                        None
                    };
                    // Reading a selection yields to GTK. Escape, focus and
                    // clipboard changes during that time still cancel this press.
                    let current = !grant.authorize_send && current();
                    // The Demo's document takes the citation itself; the clipboard stays as it was.
                    let demo = crate::demo_window::current().filter(|_| current && pasting);
                    let written =
                        (current && demo.is_none() && grant.editor.as_ref().is_none_or(|editor| editor.copy) && !text.contains('\0'))
                            .then(|| citation_content(&text, grant.html.as_deref(), grant.rtf.as_deref()))
                            .and_then(|content| {
                                let publish = |data: &gdk::ContentProvider| can_copy() && picker.publish_copy(data);
                                match &saved {
                                    Some(saved) => saved.publish(&picker.search.clipboard(), content, publish),
                                    None => publish(&content).then_some(content),
                                }
                            });
                    let published = picker.clipboard_changes.get();
                    let mut copied = written.is_some();
                    let sent = grant.destination_send.is_some();
                    let mut receipt_presentation = presentation;
                    let mut hid = false;
                    if let Some(demo) = &demo
                        && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                    {
                        picker.hide();
                        window.set_visible(false);
                        hid = true;
                        receipt_presentation = picker.presentation.get();
                        demo.insert(&text, grant.html.as_deref());
                        copied = true;
                    }
                    let mut effect = if demo.is_some() {
                        DeliveryEffect::PasteSent {}
                    } else if let Some(send) = grant.destination_send {
                        DeliveryEffect::DestinationSent { send, copied }
                    } else if copied {
                        DeliveryEffect::Copied {
                            reason: if pasting {
                                Some(CopyReason::PasteUnavailable)
                            } else {
                                None
                            },
                        }
                    } else if !current {
                        DeliveryEffect::Stopped {}
                    } else {
                        DeliveryEffect::WriteFailed {}
                    };
                    if current
                        && sent
                        && !to_editor
                        && !pasting
                        && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                    {
                        picker.hide();
                        window.set_visible(false);
                        hid = true;
                        receipt_presentation = picker.presentation.get();
                    }
                    if let Some(content) = &written
                        && pasting
                        && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                    {
                        picker.hide();
                        let keyboard = picker.delivery.keyboard.borrow().clone();
                        let display = picker.search.display();
                        picker.delivery.focus.handoff();
                        window.set_visible(false);
                        hid = true;
                        receipt_presentation = picker.presentation.get();
                        let pasted = picker
                            .delivery
                            .focus
                            .paste(
                                &display,
                                content,
                                keyboard.as_deref(),
                                started + Duration::from_millis(PASTE_DEADLINE_MS),
                                picker.keep_open.get(),
                                || {
                                    !window.is_visible()
                                        && !picker.closed.get()
                                        && attempt.is_some_and(|press| picker.presses.current(press, None))
                                        && picker.delivery.enabled.get()
                                        && picker.presentation.get() == receipt_presentation
                                },
                            )
                            .await;
                        // Nothing sent leaves only a copy; keys sent in part may have pasted.
                        effect = match pasted {
                            desktop_focus::Paste::Sent => {
                                if let Some(saved) = saved {
                                    let weak = Rc::downgrade(&picker);
                                    saved.sent(display.clipboard(), content.clone(), move || {
                                        weak.upgrade().is_some_and(|picker| {
                                            !picker.closed.get()
                                                && picker.delivery.enabled.get()
                                                && picker.delivery.give_back.get()
                                                && picker.clipboard_changes.get() == published
                                                && attempt.is_some_and(|press| picker.presses.current(press, None))
                                        })
                                    });
                                }
                                DeliveryEffect::PasteSent {}
                            }
                            desktop_focus::Paste::Refused(reason) => DeliveryEffect::Copied { reason: Some(reason) },
                            desktop_focus::Paste::Partial => DeliveryEffect::Unknown {
                                uncertainty: PasteUncertainty::PartialInput,
                            },
                        };
                    }
                    let still_ours = || {
                        picker.clipboard_changes.get() == published && picker.search.clipboard().content() == written
                    };
                    let changed = DeliveryEffect::Copied {
                        reason: Some(CopyReason::ClipboardChanged),
                    };
                    if copied
                        && !to_editor
                        && matches!(
                            effect,
                            DeliveryEffect::Copied { .. } | DeliveryEffect::DestinationSent { .. }
                        )
                    {
                        glib::timeout_future(Duration::ZERO).await;
                        if !still_ours() || effect == changed {
                            copied = false;
                            effect = match grant.destination_send {
                                Some(send) => DeliveryEffect::DestinationSent { send, copied },
                                None => changed,
                            };
                        }
                    }
                    let accepted = copied || current && grant.plan.action == DeliveryAction::SendToEditor;
                    if accepted || sent {
                        picker.enqueue(Input::Ask(Turn::ReadSettings));
                        let _ = picker.search.activate_action("app.cited-changed", None);
                    }
                    let effect_finished = timing_start();
                    let operation = delivery.clone();
                    let session = stream.session.clone();
                    let mut ack = gio::spawn_blocking(move || {
                        let request = (!to_editor).then_some(PickerDeliveryReceiptRequest {
                            delivery,
                            effect,
                            word: None,
                        });
                        let ack = if accepted {
                            DeliveryAck::Written
                        } else if matches!(effect, DeliveryEffect::Stopped {}) {
                            DeliveryAck::Stopped
                        } else {
                            DeliveryAck::Declined
                        };
                        let receipt = stream.acknowledge(ack, request);
                        (stream, receipt)
                    })
                    .await;
                    if ack.as_ref().is_ok_and(|(_, receipt)| receipt.is_ok()) {
                        timing_end("effect-to-receipt", effect_finished);
                    }
                    if picker.closed.get() {
                        return;
                    }
                    let same_presentation = picker.presentation.get() == receipt_presentation;
                    if to_editor {
                        picker.editor_delivering.set(false);
                        if same_presentation {
                            picker.editor.take();
                        }
                        match ack {
                            Ok((stream, Ok(_))) if accepted => {
                                if same_presentation && picker.search_revision.get() == submitted_revision {
                                    picker.search.set_text("");
                                }
                                if same_presentation
                                    && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                                {
                                    picker.hide();
                                    window.set_visible(false);
                                }
                                picker.resume_turns(stream);
                            }
                            Ok((stream, Err(error))) if error.kind() == io::ErrorKind::InvalidInput => {
                                if same_presentation {
                                    picker.receipt.show(&error.to_string(), false);
                                    picker.search_after_delivery(submitted_revision, false);
                                }
                                picker.resume_turns(stream);
                            }
                            _ => picker.connection_lost(false),
                        }
                        return;
                    }
                    if copied && matches!(effect, DeliveryEffect::Copied { .. }) && !still_ours() {
                        copied = false;
                        effect = changed;
                        if let Ok((mut stream, _)) = ack {
                            let delivery = operation.clone();
                            ack = gio::spawn_blocking(move || {
                                let receipt = stream.request_picker_delivery_receipt(&PickerDeliveryReceiptRequest {
                                    delivery,
                                    effect,
                                    word: None,
                                });
                                (stream, receipt.map(Some))
                            })
                            .await;
                        }
                    }
                    if copied
                        && !hid
                        && same_presentation
                        && attempt.is_some_and(|press| picker.presses.current(press, None))
                        && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                    {
                        picker.hide();
                        window.set_visible(false);
                        hid = true;
                        receipt_presentation = picker.presentation.get();
                    }
                    let (stream, receipt) = match ack {
                        Ok((stream, Ok(receipt))) => (Some(stream), Ok(receipt)),
                        _ => (
                            None,
                            if effect == changed {
                                Ok(Some(ibis_engine::picker::disconnected_receipt(changed)))
                            } else {
                                engine::system_call(move |stream| stream.lookup(operation, session)).await
                            },
                        ),
                    };
                    if picker.closed.get() {
                        return;
                    }
                    let same_presentation = same_presentation && picker.presentation.get() == receipt_presentation;
                    let (receipt, answered) = match receipt {
                        Ok(Some(receipt)) => (receipt, true),
                        _ => (ibis_engine::picker::disconnected_receipt(effect), false),
                    };
                    if same_presentation {
                        let clear = !receipt.keep_draft && !submitted_query.is_empty();
                        let focus = copied && !hid && picker.search_revision.get() == submitted_revision;
                        picker.search_after_delivery(submitted_revision, clear);
                        if focus {
                            picker.search.grab_focus_without_selecting();
                        }
                    }
                    if answered {
                        if same_presentation && hid && reopen && !receipt.keep_draft {
                            picker.reopen_pinned();
                        }
                        if sent && (!hid || !same_presentation)
                            || hid && receipt.say_outside && !picker.search.is_mapped()
                        {
                            notify("delivery", &receipt.text);
                        } else if same_presentation && receipt.show {
                            if receipt.needs_attention {
                                picker.receipt.show(&receipt.text, false);
                            } else if hid && !picker.keep_open.get() {
                                picker
                                    .search
                                    .announce(&receipt.text, gtk::AccessibleAnnouncementPriority::Medium);
                            }
                        }
                        if let Some(stream) = stream {
                            picker.resume_turns(stream);
                        } else {
                            picker.connection_lost(false);
                        }
                    } else {
                        if sent && (!hid || !same_presentation)
                            || hid && receipt.say_outside && !picker.search.is_mapped()
                        {
                            notify("delivery", &receipt.text);
                        } else if same_presentation {
                            picker.receipt.show(&receipt.text, true);
                        }
                        picker.connection_lost(false);
                    }
                }
                Ok(Reply::ChangesResynced) => {
                    picker.resume_turns(stream);
                }
                Ok(Reply::Settings(saved)) => {
                    if updating_unpaywall_email && let Some(view) = picker.settings.get() {
                        view.unpaywall_email_finished(true);
                    }
                    picker.settings_saved(&saved);
                    if clearing_history {
                        let _ = picker.search.activate_action("app.cited-changed", None);
                    }
                    picker.resume_turns(stream);
                }
                Ok(Reply::Recent(citation)) => {
                    let content = citation_content(&citation.text, citation.html.as_deref(), citation.rtf.as_deref());
                    if can_copy() && !picker.publish_copy(&content) {
                        picker.receipt.show(&word("picker-native-request-failed"), false);
                    }
                    picker.resume_turns(stream);
                }
                Ok(Reply::SettingsFile(file)) => {
                    if let Some(view) = picker.settings.get() {
                        view.open_file(&file);
                    }
                    picker.resume_turns(stream);
                }
                Ok(Reply::Opened(opened, saved)) => {
                    if reopening {
                        picker.apply_reply_query(&opened.state.query, opened.state.query_selected);
                    }
                    picker.opened(opened, saved, summoning, choosing_library, false, stream);
                }
                Ok(Reply::State(mut state)) => {
                    let current =
                        picker.search_revision.get() == submitted_revision && picker.presentation.get() == presentation;
                    // A command waits for the search it ran in; a chosen link or copy still happens.
                    let current_press =
                        !resolving_enter || attempt.is_some_and(|press| picker.presses.current(press, None));
                    if matches!(
                        state.effect,
                        Some(PickerEffect::CopyCitation { .. } | PickerEffect::Copy { .. })
                    ) && let Some(press) = attempt
                        && let Some(effect) = state.effect.take()
                    {
                        picker.perform_effect(effect, Some(press));
                    }
                    // A confirmed switch or Undo survives typing. Queue it before
                    // present_reply can discard rows for an older search.
                    if matches!(state.effect, Some(PickerEffect::ReopenLibrary {})) {
                        picker.perform_effect(PickerEffect::ReopenLibrary {}, None);
                        state.effect = None;
                    } else if !current_press
                        || !current
                            && matches!(
                                state.effect,
                                Some(
                                    PickerEffect::Run { .. }
                                        | PickerEffect::Highlights { .. }
                                        | PickerEffect::Reading { .. }
                                )
                            )
                    {
                        picker.discard_effect(state.effect.take());
                    }
                    picker.take_delivery(&mut state);
                    if state.query_set && current {
                        picker.apply_reply_query(&state.query, state.query_selected);
                    }
                    picker.present_reply(*state, stream, rows_started.filter(|_| current));
                }
                Ok(Reply::Recovered(state, words)) => {
                    let current =
                        picker.input_revision.get() == input_revision && picker.presentation.get() == presentation;
                    if current {
                        picker.apply_reply_query(&state.query, state.query_selected);
                    }
                    picker.present_reply(*state, stream, None);
                    if current && !words.is_empty() {
                        picker.set_status(&words);
                    }
                }
                Ok(Reply::Practice(result)) => {
                    if !picker.practice.get() {
                        picker.resume_turns(stream);
                        return;
                    }
                    let welcome = picker.welcome.get().filter(|_| picker.welcome_practice.get());
                    if let (Some(view), Some(text)) = (welcome, result.completed.as_ref()) {
                        view.practice_landed(text.clone(), result.cited);
                        picker.end_welcome_practice();
                        picker.resume_turns(stream);
                        return;
                    }
                    if result.state.query_set && picker.search_revision.get() == submitted_revision {
                        picker.apply_reply_query(&result.state.query, false);
                    }
                    if picker.search.text() == result.state.query {
                        let show = result
                            .completed
                            .as_deref()
                            .or_else(|| result.preview.as_ref().map(|preview| preview.text.as_str()));
                        let label = welcome
                            .and_then(|view| view.practice_hint(result.typed))
                            .unwrap_or_else(|| {
                                word(if result.completed.is_some() {
                                    "picker-native-practice-result"
                                } else {
                                    "setup-sample-title"
                                })
                            });
                        let line = show.map_or(label.clone(), |text| format!("{label}\n{text}"));
                        picker.practice_status.set_text(&line);
                        picker.practice_status.set_visible(true);
                        let can_complete = result.preview.is_some() && result.completed.is_none();
                        picker.practice_can_complete.set(can_complete);
                        let done = result.completed.is_some();
                        picker.practice_button.set_label(&word(if done {
                            "setup-own-library"
                        } else {
                            "picker-native-practice-confirm"
                        }));
                        let deliver = matches!(result.state.screen.enter_action, Some(PickerEnterAction::Deliver));
                        picker.practice_button.set_visible(deliver && (can_complete || done));
                        picker.choose_library.set_label(&word("setup-own-library"));
                        picker.choose_library.set_visible(true);
                    }
                    picker.present_reply(result.state, stream, None);
                    // Only map after replacing the previous library and draft with the
                    // engine's isolated sample state. The picker is now the child.
                    if opening_practice
                        && let Some(view) = welcome
                        && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                    {
                        view.window().set_transient_for(None::<&gtk::Window>);
                        window.set_transient_for(Some(view.window()));
                        window.set_modal(true);
                        window.present();
                    }
                    if opening_practice && picker.search.is_mapped() {
                        picker.search.grab_focus_without_selecting();
                    }
                }
                Ok(Reply::Forms(forms)) => {
                    if let Some((target, popover)) = editing.filter(|_| {
                        picker.search_revision.get() == submitted_revision && picker.presentation.get() == presentation
                    }) {
                        picker.open_editor(&target, popover, Some(&forms));
                    }
                    picker.resume_turns(stream);
                }
                Ok(Reply::FormatMenu(generation, request, result)) => {
                    if picker.presentation.get() == presentation && picker.search_revision.get() == submitted_revision {
                        picker.format.show_menu(
                            generation,
                            &request,
                            result,
                            glib::clone!(
                                #[weak]
                                picker,
                                move || picker.queue_format_read(Input::FormatPreview)
                            ),
                        );
                    }
                    picker.resume_turns(stream);
                }
                Ok(Reply::FormatPreview(generation, request, result)) => {
                    if picker.presentation.get() == presentation && picker.search_revision.get() == submitted_revision {
                        picker
                            .format
                            .show_preview(generation, &request, format::Sample::from_result(result));
                    }
                    picker.resume_turns(stream);
                }
                Ok(Reply::Diagnostics(text)) => {
                    if let Some(settings) = picker.settings.get().filter(|settings| settings.is_visible()) {
                        settings.copy_diagnostics(&text);
                    }
                    // GNOME lets only the focused app set the clipboard, so the picker shows first.
                    let copied = picker
                        .search
                        .root()
                        .and_downcast::<gtk::Window>()
                        .is_some_and(|window| {
                            window.is_visible() && {
                                picker.search.display().clipboard().set_text(&text);
                                true
                            }
                        });
                    picker.receipt.show(
                        &word(if copied {
                            "picker-native-diagnostics-copied"
                        } else {
                            "picker-native-request-failed"
                        }),
                        copied,
                    );
                    picker.resume_turns(stream);
                }
                Ok(Reply::Peek(request, result)) => {
                    let current = picker.presentation.get() == presentation
                        && picker.search_revision.get() == submitted_revision
                        && picker.revision.get() == request.revision
                        && picker.peek.borrow().as_ref() == Some(&request.item)
                        && picker
                            .peek_target
                            .borrow()
                            .as_ref()
                            .is_some_and(|row| row.id == request.item);
                    if current && !result.pending {
                        picker.show_peek_text(&result);
                    }
                    picker.resume_turns(stream);
                }
                Ok(Reply::WhyFormat(request, result)) => {
                    if picker.presentation.get() == presentation && picker.search_revision.get() == submitted_revision {
                        picker.format.show_why(
                            request,
                            result,
                            glib::clone!(
                                #[weak]
                                picker,
                                move |id| picker.enqueue(Input::Edit(PickerIntent::UseFormat { id }))
                            ),
                            glib::clone!(
                                #[weak]
                                picker,
                                move |request| picker.enqueue(Input::Ask(Turn::ChangeFormat(request)))
                            ),
                        );
                    }
                    picker.resume_turns(stream);
                }
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    picker.stream.set(Some(stream));
                    if opening_practice && picker.welcome_practice.get() {
                        picker.end_welcome_practice();
                        if let Some(view) = picker.welcome.get() {
                            view.reject_library(&error.to_string());
                        }
                        picker.next();
                        return;
                    }
                    if opening_editor.is_some()
                        && opening_editor.as_ref() == picker.editor.borrow().as_ref()
                        && picker.presentation.get() == presentation
                    {
                        if let Some(window) = picker.search.root().and_downcast::<gtk::Window>() {
                            picker.step_aside(&window);
                        }
                        return;
                    }
                    // The engine's own notice says so and offers to try again.
                    if engine::reason(&error) == Some(ErrorReason::NotTaken) {
                        if !picker.search.is_mapped() || picker.presentation.get() != presentation {
                            notify("delivery", &error.to_string());
                        }
                        if picker.presentation.get() == presentation {
                            picker
                                .pending
                                .borrow_mut()
                                .push_front(Input::Ask(Turn::Recover(String::new())));
                        }
                        picker.next();
                        return;
                    }
                    // What was typed ahead waits on the refusal too, until nothing newer is on its way.
                    if picking
                        && picker.input_revision.get() == input_revision
                        && picker.presentation.get() == presentation
                    {
                        picker.advance_input();
                        picker
                            .pending
                            .borrow_mut()
                            .push_front(Input::Ask(Turn::Recover(error.to_string())));
                        picker.next();
                        return;
                    }
                    if let Some((target, popover)) = editing {
                        if picker.search_revision.get() == submitted_revision
                            && picker.presentation.get() == presentation
                        {
                            picker.open_editor(&target, popover, None);
                        }
                    } else if copying_recent {
                        notify("copy-recent", &error.to_string());
                        picker.enqueue(Input::Ask(Turn::ReadSettings));
                    } else if reading_settings {
                        if discovering && picker.offering_sources.replace(false) {
                            picker.show_library_problem(&error.to_string());
                        }
                        if let Some(view) = picker.settings.get() {
                            view.unavailable();
                        }
                        if let Some(view) = picker.welcome.get() {
                            view.unavailable();
                        }
                    } else if updating_unpaywall_email {
                        if let Some(view) = picker.settings.get() {
                            view.unpaywall_email_finished(false);
                        }
                    } else if changing_preference {
                        if let Some(view) = picker.settings.get() {
                            view.rejected_preference();
                        }
                    } else if choosing_library {
                        picker.choose_library.set_sensitive(true);
                        picker.show_library_problem(&error.to_string());
                    } else if !reading_format && picker.format.reference_query() == submitted_query {
                        // The engine's own words for what it refused.
                        picker.set_status(&error.to_string());
                    }
                    picker.next();
                }
                Err(_) => picker.connection_lost(summoning),
            }
        });
    }

    pub(super) fn copy_online_result(&self) {
        if let Some(text) = self.online_result.borrow().as_deref() {
            self.search.clipboard().set_text(text);
        }
    }
}
