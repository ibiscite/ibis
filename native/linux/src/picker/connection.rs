//! One ordered transport to the relay. GTK posts immediately. Only library,
//! settings and reader requests have replies that affect their windows.
use super::*;
use futures_util::future::{Either, select};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

pub(super) enum Message {
    Typed {
        number: u64,
        text: String,
    },
    Press(PickerPress, u64),
    Done(PickerDone),
    Native(Turn, u64),
    Preview(
        &'static str,
        serde_json::Value,
        tokio::sync::oneshot::Sender<preview_client::Result>,
    ),
}

enum Incoming {
    News(Event),
    Task(Arc<PickerTaskNews>, Option<u64>),
    Native(io::Result<Reply>, Request),
    Failed(String),
}

#[derive(Clone, Copy)]
enum Request {
    Open,
    Library,
    Settings,
    Email,
    History,
    Preference,
    Recent(u64),
    Other,
}

impl Request {
    fn of(turn: &Turn) -> Self {
        match turn {
            Turn::Open { .. } => Self::Open,
            Turn::ChooseLibrary(_)
            | Turn::ChooseZotero
            | Turn::StartLibrary(_)
            | Turn::RestoreNightly
            | Turn::UndoReset(_) => Self::Library,
            Turn::ReadSettings | Turn::Discover => Self::Settings,
            Turn::ChangeSettings(Change::SetUnpaywallEmail { .. }) => Self::Email,
            Turn::ChangeSettings(Change::ClearHistory {}) => Self::History,
            Turn::ChangeSettings(_) => Self::Preference,
            _ => Self::Other,
        }
    }
}

// The relay has one outstanding RPC per stream. Never wait for a scene to
// send the next message, and never reconstruct a press from the latest news.
async fn transport(mut stream: Stream, mut rx: UnboundedReceiver<Message>, tx: UnboundedSender<Incoming>) {
    let Some(mut news) = stream.changes.take() else { return };
    let mut opening = None;
    // Drain news before dispatching the next press. Bind its clipboard
    // guard here, before the news or the task can wait behind GTK work.
    // Task news has no press id. Only the opening and stream order link it
    // to a press, so a task deferred past a later RPC remains ambiguous.
    let mut origin: Option<(u64, u64)> = None;
    loop {
        let message = match select(Box::pin(news.recv()), Box::pin(rx.recv())).await {
            Either::Left((Some(events), _)) => {
                for event in events {
                    let item = match event {
                        Event::Task { task } => {
                            let count = origin
                                .filter(|(opening, _)| *opening == task.opening)
                                .map(|(_, count)| count);
                            Incoming::Task(task, count)
                        }
                        event => Incoming::News(event),
                    };
                    if tx.send(item).is_err() {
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
            Message::Press(press, count) => {
                let heard = stream.request_picker_press(&press);
                if heard.is_ok() && !matches!(press.what, PickerTouch::Leave {}) {
                    origin = Some((press.opening, count));
                }
                heard
            }
            Message::Done(done) => stream.request_picker_done(&done),
            Message::Native(turn, count) => {
                let kind = if matches!(turn, Turn::CopyRecent(..)) {
                    Request::Recent(count)
                } else {
                    Request::of(&turn)
                };
                let result = stream.turn(turn);
                if let Ok(Reply::Opened(opened, _)) = &result {
                    opening = Some(opened.revision);
                    origin = None;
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
        if let Err(error) = heard
            && tx.send(Incoming::Failed(error.to_string())).is_err()
        {
            return;
        }
    }
}

impl Picker {
    pub(super) fn start(self: &Rc<Self>, summoned: bool) {
        let Ok((process, stream)) = Process::start_picker() else {
            return self.disconnected();
        };
        let id = process.id();
        self.process.replace(Some(process));
        let (sender, rx) = mpsc::unbounded_channel();
        self.sender.replace(Some(sender));
        let (tx, mut incoming) = mpsc::unbounded_channel();
        std::thread::spawn(move || {
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() {
                runtime.block_on(transport(stream, rx, tx));
            }
        });
        let (tasks, mut work) = mpsc::unbounded_channel::<(Arc<PickerTaskNews>, Option<u64>)>();
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Some((task, count)) = work.recv().await {
                let Some(picker) = weak.upgrade().filter(|p| p.connected(id)) else {
                    return;
                };
                picker.task(&task, count).await;
            }
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Some(item) = incoming.recv().await {
                let Some(picker) = weak.upgrade().filter(|p| p.connected(id)) else {
                    return;
                };
                match item {
                    Incoming::News(Event::Scene { scene }) => picker.draw(scene),
                    Incoming::Task(task, count) => {
                        let _ = tasks.send((task, count));
                    }
                    Incoming::News(Event::Settings { .. }) => picker.native(Turn::ReadSettings),
                    Incoming::News(Event::Opened { opening }) if Some(opening.revision) == picker.opening.get() => {
                        if let Some(opened) = Arc::into_inner(opening) {
                            picker.opened(opened, true);
                        }
                    }
                    Incoming::News(_) => {}
                    Incoming::Native(result, kind) => picker.reply(result, kind),
                    Incoming::Failed(text) => picker.set_status(&text),
                }
            }
            if let Some(picker) = weak.upgrade().filter(|p| p.connected(id)) {
                picker.disconnected();
            }
        });
        self.open(summoned, false);
    }

    fn connected(&self, id: u64) -> bool {
        !self.closed.get() && self.process.borrow().as_ref().map(Process::id) == Some(id)
    }

    fn disconnected(&self) {
        self.sender.take();
        self.process.take();
        self.opening.set(None);
        self.scene.take();
        self.cancel_speech();
        if let Some(first) = self.first_open.take() {
            first(false);
        }
        self.failed();
    }

    pub(super) fn send(&self, message: Message) {
        if let Some(sender) = self.sender.borrow().as_ref()
            && sender.send(message).is_err()
        {
            self.failed();
        }
    }

    pub(super) fn press(&self, at: Drawn, what: PickerTouch) {
        self.send(Message::Press(at.press(what), at.clipboard));
    }

    pub(super) fn summoned(self: &Rc<Self>) {
        if self.process.borrow().is_none() {
            self.start(true);
        } else {
            self.open(true, false);
        }
    }

    pub(super) fn open(&self, summoned: bool, reload: bool) {
        self.native(Turn::Open {
            foreground_document: self.delivery.focus.take_document(),
            editor: self.editor.borrow().clone(),
            writer_token: self.writer_token.borrow().clone(),
            file: self.file.borrow().clone(),
            reload,
            summoned,
            paste_ready: self.paste_ready(),
            app: self.delivery.focus.app(),
        });
    }

    pub(super) fn copy_recent(&self, action: RecentAction) {
        self.native(Turn::CopyRecent(action, self.open_library()));
    }

    pub(super) fn native(&self, turn: Turn) {
        if matches!(Request::of(&turn), Request::Open | Request::Library) {
            self.opening.set(None);
            self.cancel_speech();
            self.typed.set(0);
            self.assigned.borrow_mut().clear();
        }
        self.send(Message::Native(turn, self.clipboard_changes.get()));
    }

    fn reply(self: &Rc<Self>, result: io::Result<Reply>, kind: Request) {
        if matches!(kind, Request::Email)
            && let Some(view) = self.settings.get()
        {
            view.unpaywall_email_finished(result.is_ok());
        }
        match result {
            Ok(Reply::Opened(opened, saved)) => {
                if let Some(saved) = saved {
                    self.file.take();
                    self.settings_saved(&saved);
                    if self.welcome.get().is_some_and(|v| v.is_visible()) {
                        self.native(Turn::Discover);
                    }
                }
                self.opened(*opened, false);
            }
            Ok(Reply::Settings(saved)) => {
                self.settings_saved(&saved);
                if matches!(kind, Request::History) {
                    let _ = self.search.activate_action("app.cited-changed", None);
                }
            }
            Ok(Reply::SettingsFile(file)) => {
                if let Some(view) = self.settings.get() {
                    view.open_file(&file);
                }
            }
            Ok(Reply::Diagnostics(text)) => {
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
                    Request::Preference => {
                        if let Some(view) = self.settings.get() {
                            view.rejected_preference();
                        }
                    }
                    Request::Open => {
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

    fn opened(self: &Rc<Self>, opened: PickerOpenResult, completing: bool) {
        self.opening.set(Some(opened.revision));
        self.delivery
            .enabled
            .set(opened.tray_paste.as_ref().is_some_and(|paste| paste.enabled));
        self.placement.preference.set(Some(opened.picker_placement));
        self.apply_picker_preferences(opened.picker_size, opened.search_icon);
        self.apply_look(opened.appearance, opened.accent, opened.density, opened.text_size);
        self.item_icons(opened.show_item_type);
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
        self.locators.replace(opened.locators);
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
