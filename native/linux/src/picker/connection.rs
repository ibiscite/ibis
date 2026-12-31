//! One ordered transport to the engine. GTK posts immediately. Only library,
//! settings and reader requests have replies that affect their windows.
use super::*;
use crate::saves::Save;
use futures_util::future::{Either, select};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

pub(super) enum Message {
    Typed {
        number: u64,
        text: String,
    },
    Press(PickerPress),
    Done(PickerDone),
    Native(Turn, Request),
    Preview(
        &'static str,
        serde_json::Value,
        tokio::sync::oneshot::Sender<preview_client::Result>,
    ),
}

/// A message in its turn, and what Quit waits for if it may change something.
pub(super) type Queued = (Message, Option<Save>);

impl Message {
    fn save(&self) -> Option<Save> {
        let changes = match self {
            Self::Press(_) | Self::Done(_) => true,
            Self::Native(turn, _) => !matches!(
                turn,
                Turn::Open { .. }
                    | Turn::Practice(_)
                    | Turn::ReadSettings
                    | Turn::Discover
                    | Turn::Diagnostics(_)
                    | Turn::CopyRecent(..)
            ),
            // The preview client holds its own until the answer.
            Self::Typed { .. } | Self::Preview(..) => false,
        };
        changes.then(Save::begin)
    }
}

enum Incoming {
    News(Event),
    Native(io::Result<Reply>, Request),
    Failed(String),
}

pub(super) enum Request {
    Open(Option<Box<PickerReaderPage>>, Option<Box<desktop_focus::ClueSource>>),
    Practice,
    Library,
    Settings,
    FinishWelcome,
    Recent(u64),
    Other,
}

impl Request {
    fn of(turn: &Turn, clipboard: u64) -> Self {
        match turn {
            Turn::Open { .. } => Self::Open(None, None),
            Turn::CopyRecent(..) => Self::Recent(clipboard),
            Turn::Practice(_) => Self::Practice,
            Turn::ChooseLibrary(_)
            | Turn::ChooseZotero
            | Turn::StartLibrary(_)
            | Turn::RestoreNightly
            | Turn::UndoReset(_) => Self::Library,
            Turn::ReadSettings | Turn::Discover => Self::Settings,
            Turn::ChangeSettings(Change::FinishWelcome { .. }) => Self::FinishWelcome,
            _ => Self::Other,
        }
    }
}

// The link has one outstanding RPC per stream. Never wait for a scene to
// send the next message, and never reconstruct a press from the latest news.
async fn transport(mut stream: Stream, mut rx: UnboundedReceiver<Queued>, tx: UnboundedSender<Incoming>) {
    let Some(mut news) = stream.changes.take() else { return };
    let mut opening = None;
    loop {
        let (message, save) = match select(Box::pin(news.recv()), Box::pin(rx.recv())).await {
            Either::Left((Some(events), _)) => {
                for event in events {
                    if tx.send(Incoming::News(event)).is_err() {
                        return;
                    }
                }
                continue;
            }
            Either::Right((Some(message), _)) => message,
            _ => return,
        };
        let heard = match message {
            Message::Typed { number, text } => {
                let Some(opening) = opening else { continue };
                stream.request_picker_typed(&PickerTyped { opening, number, text })
            }
            Message::Press(press) => stream.request_picker_press(&press),
            Message::Done(done) => stream.request_picker_done(&done),
            Message::Native(turn, kind) => {
                let result = stream.turn(turn);
                if let Some(save) = save {
                    save.end(&result);
                }
                if let Ok(Reply::Opened(opened, _)) = &result {
                    opening = Some(opened.revision);
                } else if matches!(kind, Request::Open(..) | Request::Practice | Request::Library) {
                    opening = None;
                }
                if tx.send(Incoming::Native(result, kind)).is_err() {
                    return;
                }
                continue;
            }
            Message::Preview(method, params, answer) => {
                let _ = answer.send(stream.preview_turn(method, params));
                continue;
            }
        };
        if let Some(save) = save {
            save.end(&heard);
        }
        if let Err(error) = heard
            && tx.send(Incoming::Failed(error.to_string())).is_err()
        {
            return;
        }
    }
}

impl Picker {
    pub(super) fn start(self: &Rc<Self>, summoned: bool, page: Option<PickerReaderPage>) {
        self.connect_session(summoned, page, None);
    }

    fn connect_session(self: &Rc<Self>, summoned: bool, page: Option<PickerReaderPage>, mut previous: Option<u64>) {
        let Ok((process, stream)) = Process::start_picker() else {
            return self.disconnected();
        };
        let id = process.id();
        self.process.replace(Some(process));
        let (sender, rx) = mpsc::unbounded_channel();
        self.sender.replace(Some(sender));
        let (tx, mut incoming) = mpsc::unbounded_channel();
        let recovering = previous.is_some();
        std::thread::spawn(move || {
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() {
                runtime.block_on(transport(stream, rx, tx));
            }
        });
        let (tasks, mut work) = mpsc::unbounded_channel::<Arc<PickerTaskNews>>();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Some(task) = work.recv().await {
                let Some(picker) = weak.upgrade().filter(|p| p.connected(id)) else {
                    return;
                };
                picker.task(&task).await;
            }
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Some(item) = incoming.recv().await {
                let Some(picker) = weak.upgrade().filter(|p| p.connected(id)) else {
                    return;
                };
                match item {
                    Incoming::News(Event::Scene { scene }) => {
                        if picker.opening.get() == Some(scene.opening) {
                            picker.draw(scene);
                            if let Some(view) = picker.welcome.get().filter(|v| v.waiting_for_shortcut())
                                && let Some(window) = picker.search.root().and_downcast::<gtk::Window>()
                                && window.is_modal()
                            {
                                view.practice_progress(!picker.search.text().is_empty());
                                if !window.is_visible() {
                                    picker.fit_frame();
                                    window.present();
                                    picker.search.grab_focus_without_selecting();
                                }
                            }
                        }
                    }
                    Incoming::News(Event::Task { task }) => {
                        let _ = tasks.send(task);
                    }
                    Incoming::News(Event::Settings { .. }) => picker.native(Turn::ReadSettings),
                    Incoming::News(Event::Opened { opening }) if Some(opening.revision) == picker.opening.get() => {
                        if let Some(opened) = Arc::into_inner(opening) {
                            picker.opened(opened, true);
                        }
                    }
                    Incoming::News(_) => {}
                    Incoming::Native(result, kind) => {
                        let opened = matches!(result, Ok(Reply::Opened(..)));
                        picker.reply(result, kind);
                        if opened && let Some(old) = previous.take() {
                            preview_window::resume(old, || picker.preview_client());
                        }
                    }
                    Incoming::Failed(text) => picker.set_status(&text),
                }
            }
            if let Some(picker) = weak.upgrade().filter(|p| p.connected(id)) {
                // A replacement gets a fresh queue and a fresh scene. Neither an
                // old press nor the outcome of an old task can enter that queue.
                if previous.is_none() && picker.process.borrow().as_ref().is_some_and(Process::lost) {
                    let page = picker.reader_page.take().map(|page| *page);
                    picker.scene.take();
                    picker.held.borrow_mut().clear();
                    picker.connect_session(false, page, Some(id));
                } else {
                    picker.disconnected();
                }
            }
        });
        if recovering && self.welcome.get().is_some_and(|view| view.waiting_for_shortcut()) {
            self.practice();
        } else {
            self.open_with_page(summoned, false, page);
        }
        if recovering && !self.search.text().is_empty() && !self.composing.get() {
            self.send_text();
        }
        self.native(Turn::ReadSettings);
    }

    fn connected(&self, id: u64) -> bool {
        !self.closed.get() && self.process.borrow().as_ref().map(Process::id) == Some(id)
    }

    fn disconnected(&self) {
        self.close_quick_look();
        self.sender.take();
        self.process.take();
        self.reader_page.take();
        self.opening.set(None);
        self.scene.take();
        self.cancel_menu_input();
        self.cancel_speech();
        if let Some(first) = self.first_open.take() {
            first(false);
        }
        self.failed();
    }

    pub(super) fn send(&self, message: Message) {
        let save = message.save();
        if let Some(sender) = self.sender.borrow().as_ref()
            && sender.send((message, save)).is_err()
        {
            self.failed();
        }
    }

    pub(super) fn press(&self, at: Drawn, what: PickerTouch) {
        if self.process.borrow().as_ref().map(Process::id) == at.connection {
            self.send(Message::Press(at.press(what)));
        }
    }

    pub(super) fn summoned(self: &Rc<Self>, page: Option<PickerReaderPage>, choose: Option<PickerChoose>) {
        self.choose.set(choose);
        if self.process.borrow().is_none() {
            self.start(true, page);
        } else {
            self.open_with_page(true, false, page);
        }
    }

    pub(super) fn open(&self, summoned: bool, reload: bool) {
        self.open_with_page(summoned, reload, None);
    }

    pub(super) fn open_with_page(&self, summoned: bool, reload: bool, page: Option<PickerReaderPage>) {
        let paste_ready = self.paste_ready();
        let turn = Turn::Open {
            choose: self.choose.get(),
            presentation: Box::new(ibis_core::contract::picker::PickerPresentation {
                foreground_document: self.delivery.focus.take_document(),
                text: self.delivery.focus.text(),
                copy: (!paste_ready).then_some(CopyReason::PasteUnavailable),
                paste_ready,
                crash_report: self.report.as_ref().map(crash::Report::written),
                update_ready: settings::updates::ready(),
                copy_file: true,
                offer_login: crate::demo_window::current().is_none() && settings::login::can_enable(),
                ..Default::default()
            }),
            editor: self.editor.borrow().clone(),
            writer_token: self.writer_token.borrow().clone(),
            file: self.file.borrow().clone(),
            reload,
            summoned,
            app: self.delivery.focus.app(),
        };
        let source = self
            .delivery
            .focus
            .take_clue()
            .filter(|_| summoned && !reload && page.is_none());
        self.request(turn, Request::Open(page.map(Box::new), source));
    }

    pub(super) fn practice(&self) {
        if let Some(request) = self.welcome.get().and_then(|view| view.practice_request()) {
            self.native(Turn::Practice(request));
        }
    }

    // Only the sample is modal over Welcome. Release the modal relationship
    // before resuming the real library and returning focus to the sheet.
    pub(super) fn finish_practice(&self, window: &gtk::Window) -> bool {
        let Some(view) = self.welcome.get().filter(|_| window.is_modal()) else {
            return false;
        };
        self.step_aside(window);
        window.set_modal(false);
        window.set_transient_for(None::<&gtk::Window>);
        view.window().set_transient_for(Some(window));
        view.cancel_practice();
        if view.is_visible() {
            view.window().present();
        }
        self.open(false, false);
        true
    }

    pub(super) fn native(&self, turn: Turn) {
        let kind = Request::of(&turn, self.clipboard_changes.get());
        self.request(turn, kind);
    }

    fn request(&self, turn: Turn, kind: Request) {
        if matches!(kind, Request::Open(..) | Request::Practice | Request::Library) {
            self.close_quick_look();
            self.screen_on_open.set(false);
            self.reader_page.take();
            self.cancel_clue();
            self.opening.set(None);
            self.fields.set_sensitive(true);
            self.cancel_menu_input();
            self.cancel_speech();
            self.typed.set(0);
            self.assigned.borrow_mut().clear();
        }
        self.send(Message::Native(turn, kind));
    }

    fn reply(self: &Rc<Self>, result: io::Result<Reply>, kind: Request) {
        if matches!(kind, Request::FinishWelcome)
            && let Some(view) = self.welcome.get()
        {
            let status = result.as_ref().map(|_| ()).map_err(|e| e.to_string());
            view.finish_reply(status.as_ref().map(|_| ()).map_err(String::as_str));
        }
        match result {
            Ok(Reply::Opened(opened, _)) if matches!(kind, Request::Practice) => {
                let Some(view) = self.welcome.get().filter(|v| v.waiting_for_shortcut()) else {
                    self.open(false, false);
                    return;
                };
                let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
                    return;
                };
                self.forms.replace(opened.forms);
                self.begin_opening(opened.revision, kind);
                view.window().set_transient_for(None::<&gtk::Window>);
                window.set_transient_for(Some(view.window()));
                window.set_modal(true);
            }
            Ok(Reply::Opened(opened, saved)) => {
                self.begin_opening(opened.revision, kind);
                if let Some(saved) = saved {
                    self.file.take();
                    self.settings_saved(&saved);
                    if self.welcome.get().is_some_and(|v| v.is_visible()) {
                        self.native(Turn::Discover);
                    }
                }
                self.opened(*opened, false);
            }
            Ok(Reply::Settings(saved)) => self.settings_saved(&saved),
            Ok(Reply::Diagnostics(text)) => {
                let Some(_write) = self.delivery.clipboard.write.try_lock() else {
                    return self.failed();
                };
                if let Some(settings) = self.settings.get().filter(|s| s.is_visible()) {
                    settings.copy_diagnostics(&text);
                } else if self.search.is_mapped() {
                    self.search.clipboard().set_text(&text);
                    self.set_status(&word("picker-native-diagnostics-copied"));
                }
            }
            Ok(Reply::Recent(citation)) => {
                let Request::Recent(count) = kind else {
                    return self.failed();
                };
                glib::spawn_future_local(glib::clone!(
                    #[weak(rename_to=picker)]
                    self,
                    async move {
                        if !picker
                            .copy(&citation.text, citation.html.as_deref(), citation.rtf.as_deref(), count)
                            .await
                        {
                            picker.failed();
                        }
                    }
                ));
            }
            Err(error) => {
                let text = error.to_string();
                match kind {
                    Request::Library => {
                        self.show_library_problem(&text);
                        self.open(false, false);
                    }
                    Request::Settings => {
                        if self.offering_sources.replace(false) {
                            self.show_library_problem(&text);
                        }
                        if let Some(view) = self.settings.get() {
                            view.unavailable();
                        }
                        if let Some(view) = self.welcome.get() {
                            view.unavailable();
                        }
                    }
                    Request::Practice => {
                        if let Some(view) = self.welcome.get() {
                            view.cancel_practice();
                        }
                        self.show_library_problem(&text);
                        self.open(false, false);
                    }
                    Request::Open(..) => {
                        self.scene.take();
                        self.fields.set_sensitive(false);
                        self.above.set_visible(false);
                        self.list.set_visible(false);
                        self.panel.set_visible(false);
                        self.paper.set_visible(false);
                        self.shelf_home.set_visible(false);
                        self.notice.set_visible(false);
                        self.footer.set_visible(false);
                        if let Some(first) = self.first_open.take() {
                            first(false);
                        }
                        self.set_status(&text);
                    }
                    _ => self.set_status(&text),
                }
            }
        }
    }

    pub(super) fn begin_opening(&self, opening: u64, request: Request) {
        self.menu_return.take();
        self.opening.set(Some(opening));
        self.cancel_clue();
        if let Request::Open(page, source) = request {
            self.reader_page.replace(page);
            self.clue.replace(source);
        } else {
            self.reader_page.take();
        }
    }

    fn opened(self: &Rc<Self>, opened: PickerOpenResult, completing: bool) {
        self.delivery.enabled.set(opened.paste_enabled);
        self.placement.preference.set(Some(opened.picker_placement));
        self.apply_picker_preferences(opened.picker_size, opened.search_icon);
        self.apply_look(opened.appearance, opened.accent, opened.density, opened.text_size);
        self.row_style(opened.show_item_type, opened.density);
        if !opened
            .libraries
            .first()
            .is_some_and(|library| library.condition == PickerLibraryCondition::Loading)
        {
            tray::opened(opened.tray_library, opened.tray_paste);
            self.update_paste_access();
        }
        self.library_file
            .replace(opened.libraries.first().and_then(|lib| lib.file.clone()));
        self.library_extensions.replace(opened.library_extensions);
        self.forms.replace(opened.forms);
        let _ = self
            .search
            .activate_action("app.library-changed", Some(&completing.to_variant()));
        if let Some(first) = self.first_open.take() {
            first(opened.first_run);
        }
    }
}
/// What the engine cannot see about this app and system: versions, never library data.
pub(super) fn shell_facts(shortcut_registered: bool) -> ShellFacts {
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
