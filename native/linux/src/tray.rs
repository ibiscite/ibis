//! Export the desktop's standard tray item and its menu, laid out as the Mac's menu bar menu.
use ibis_core::contract::picker::{
    ProjectAppendUndo, ProjectDecideRequest, ProjectOpenReference, RecentCopy, TrayLibrary, TrayLibraryCommand,
    TrayPaste,
};
use ibis_core::contract::settings::SettingsResult;
use ibis_core::contract::system_actions::{AiAdditionState, RecentAction, SystemActionResult};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc;
use zbus::{
    Connection, Proxy,
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, OwnedValue, Str, Value},
};

use crate::icons;
use ibis_engine::settings::declaration::{self, HelpCommand, Platform, StatusCommand};

/// The Help submenu's items take ids from here, after the top level's.
const HELP_IDS: i32 = i32::MAX - 1000;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Library(TrayLibraryCommand, Option<String>),
    /// The Ibis window, for jobs that take minutes.
    IbisWindow,
    /// Read words from the screen and search for them.
    SearchFromScreen,
    Settings,
    /// An item of the Help submenu, declared once for every system, with its link.
    Help(HelpCommand),
    /// Pause or resume every AI app's access.
    PauseAi(bool),
    AllowPaste,
    PausePaste(bool),
    UndoProjectAppend(ProjectAppendUndo),
    DecideProject(ProjectDecideRequest),
    /// Copy one of the recent citations again.
    CopyRecent(RecentAction),
    OpenPreview,
    OpenRecentPreview(ibis_engine::preview::contract::PreviewTargetRequest, Option<String>),
    ReviewAiAdditions,
    /// The Ibis window's Paste to Add.
    AddReference,
    Quit,
}

/// What the menu shows that changes while Ibis runs.
#[derive(Clone, Default, PartialEq, Eq)]
struct State {
    // D-Bus sends only an integer. Carry an id across layouts only for the
    // same delivery and rendering. Cleared items never regain their old ids.
    recent_ids: Vec<(RecentAction, i32)>,
    offset: i32,
    /// The live opening shortcut, as the desktop names it.
    shortcut: Option<String>,
    /// The library the picker opened, or none yet.
    library: Option<TrayLibrary>,
    /// Whether AI access is paused, and whether the menu offers to change that.
    paused: bool,
    can_pause_ai: bool,
    /// When an AI app last asked, and how far reading PDFs for them has come.
    ai_notes: Vec<String>,
    /// Saved preference and the desktop grant, once Settings have arrived.
    paste: Option<TrayPaste>,
    granted: bool,
    append: Option<ProjectAppendUndo>,
    /// Cited references that are not in their project's bibliography.
    open: Vec<ProjectOpenReference>,
    /// The engine's latest delivered citations, newest first: what the menu shows and what it copies.
    recent: Vec<RecentCopy>,
    preview: Vec<(
        String,
        ibis_engine::preview::contract::PreviewTargetRequest,
        Option<String>,
    )>,
    ai_additions: Option<String>,
    /// The engine's words for the newer version that waits, if one does.
    update: Option<String>,
}

enum Entry {
    Run(Action, String),
    Note(String),
    Separator,
    /// A submenu: its label and items.
    Submenu(String, Vec<Entry>),
}

/// Help as the engine declares it, with a separator before each new group.
fn help_entries() -> Vec<Entry> {
    let mut entries = Vec::new();
    for item in declaration::help(Platform::Linux) {
        if item.group_start && !entries.is_empty() {
            entries.push(Entry::Separator);
        }
        entries.push(Entry::Run(Action::Help(item.command), crate::word(item.label)));
    }
    entries
}

impl State {
    fn change(&mut self, edit: impl FnOnce(&mut Self)) -> Option<u32> {
        let before = self.clone();
        edit(self);
        if *self == before {
            return None;
        }
        let old = before.rows();
        self.offset = old.last;
        self.recent_ids = old
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let Entry::Run(Action::CopyRecent(action), _) = entry else {
                    return None;
                };
                self.recent
                    .iter()
                    .any(|copy| &copy.action == action)
                    .then(|| (action.clone(), old.ids[index]))
            })
            .collect();
        Some(self.offset as u32)
    }

    /// The menu as the engine declares it for every system: each place in its
    /// order, a separator before each group that shows anything.
    fn entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut separator = false;
        for item in declaration::status_menu(Platform::Linux) {
            separator |= item.group_start;
            let place = self.place(item.command);
            if place.is_empty() {
                continue;
            }
            if separator && !entries.is_empty() {
                entries.push(Entry::Separator);
            }
            separator = false;
            entries.extend(place);
        }
        entries
    }

    /// What one declared place shows now; nothing when it has nothing to offer.
    fn place(&self, command: StatusCommand) -> Vec<Entry> {
        let word = crate::word;
        match command {
            StatusCommand::Open => {
                let open = match &self.shortcut {
                    Some(shortcut) => crate::catalogue::text("app-tray-open-shortcut", None, &[("shortcut", shortcut)])
                        .unwrap_or_else(|| word("app-tray-open")),
                    None => word("app-tray-open"),
                };
                vec![Entry::Run(Action::Open, open)]
            }
            StatusCommand::SearchFromScreen => {
                vec![Entry::Run(
                    Action::SearchFromScreen,
                    word("picker-native-search-from-screen"),
                )]
            }
            StatusCommand::IbisWindow => vec![Entry::Run(Action::IbisWindow, word("home-open"))],
            StatusCommand::OpenPreview => {
                let mut entries = vec![Entry::Run(Action::OpenPreview, word("preview-open"))];
                entries.extend(self.preview.iter().map(|(title, target, library)| {
                    Entry::Run(
                        Action::OpenRecentPreview(target.clone(), library.clone()),
                        title.chars().take(60).collect(),
                    )
                }));
                entries
            }
            StatusCommand::AddReference => vec![Entry::Run(Action::AddReference, word("picker-add-reference"))],
            StatusCommand::RecentCitations if !self.recent.is_empty() => {
                let mut entries = vec![Entry::Note(word("picker-tray-recent-citations"))];
                entries.extend(
                    self.recent
                        .iter()
                        .map(|copy| Entry::Run(Action::CopyRecent(copy.action.clone()), copy.label.clone())),
                );
                entries
            }
            StatusCommand::Library => {
                let empty;
                let library = match &self.library {
                    Some(library) => library,
                    None => {
                        empty = declaration::tray_library(crate::catalogue::language(), None, None, None, None);
                        &empty
                    }
                };
                let mut entries = vec![
                    Entry::Note(word("app-tray-library")),
                    Entry::Note(library.summary.clone()),
                ];
                entries.extend(
                    library.actions.iter().map(|item| {
                        Entry::Run(Action::Library(item.command, library.file.clone()), item.label.clone())
                    }),
                );
                entries
            }
            StatusCommand::ReviewAiAdditions => self
                .ai_additions
                .iter()
                .map(|label| Entry::Run(Action::ReviewAiAdditions, label.clone()))
                .collect(),
            StatusCommand::UndoProjectAppend => self
                .append
                .iter()
                .map(|append| Entry::Run(Action::UndoProjectAppend(append.clone()), append.title.clone()))
                .collect(),
            StatusCommand::OpenProjectReferences => self
                .open
                .iter()
                .map(|open| {
                    let actions = open.actions.iter().map(|action| {
                        let request = ProjectDecideRequest {
                            id: open.id.clone(),
                            decision: action.decision,
                        };
                        Entry::Run(Action::DecideProject(request), action.label.clone())
                    });
                    let reason = std::iter::once(Entry::Note(open.text.clone()));
                    Entry::Submenu(open.title.clone(), reason.chain(actions).collect())
                })
                .collect(),
            StatusCommand::PasteAccess => {
                let Some(paste) = &self.paste else { return Vec::new() };
                let mut entries = Vec::new();
                if !self.granted
                    && let Some(label) = &paste.allow
                {
                    entries.push(Entry::Run(Action::AllowPaste, label.clone()));
                }
                entries.push(Entry::Run(Action::PausePaste(paste.enabled), paste.label.clone()));
                entries
            }
            StatusCommand::AiAccess => {
                let label = if self.paused {
                    "settings-resume-ai"
                } else {
                    "settings-pause-ai"
                };
                let control = self
                    .can_pause_ai
                    .then(|| Entry::Run(Action::PauseAi(!self.paused), word(label)));
                control
                    .into_iter()
                    .chain(self.ai_notes.iter().cloned().map(Entry::Note))
                    .collect()
            }
            StatusCommand::Settings => vec![Entry::Run(Action::Settings, word("app-tray-settings"))],
            // Only while a newer version waits; Settings has Install.
            StatusCommand::Update => self
                .update
                .iter()
                .map(|label| Entry::Run(Action::Settings, label.clone()))
                .collect(),
            StatusCommand::Help => vec![Entry::Submenu(word("app-tray-help"), help_entries())],
            StatusCommand::Quit => vec![Entry::Run(Action::Quit, word("picker-native-quit"))],
            StatusCommand::RecentCitations => Vec::new(),
        }
    }
}

static SHOWN: OnceLock<(Connection, Arc<Mutex<State>>)> = OnceLock::new();

/// Show the live shortcut beside Open Ibis.
pub fn set_shortcut(shortcut: Option<&str>) {
    change(|state| state.shortcut = shortcut.map(str::to_owned));
}

pub fn opened(library: TrayLibrary, paste: Option<TrayPaste>) {
    change(|state| {
        state.library = Some(library);
        state.paste = paste;
    });
}

pub fn settings(saved: &SettingsResult) {
    change(|state| {
        state.library.get_or_insert_with(|| saved.tray_library.clone());
        state.paused = saved.pause_ai;
        state.recent.clone_from(&saved.recent_copies);
        state.paste = Some(saved.tray_paste.clone());
    });
    refresh_ai();
}

/// Ask again what the menu says about AI apps, after Settings changed or one of them asked.
pub fn refresh_ai() {
    gtk::glib::spawn_future_local(async {
        let Ok(SystemActionResult::AiStatus {
            paused,
            can_pause,
            last_request_ms,
            pdf_index,
            ..
        }) = crate::engine::system_call(crate::engine::Stream::ai_status).await
        else {
            return;
        };
        let last = last_request_ms
            .and_then(|ms| gtk::glib::DateTime::from_unix_local((ms / 1000) as i64).ok())
            .and_then(|at| {
                let time = crate::settings::updates::when(&at);
                crate::catalogue::text("picker-tray-last-ai-request", None, &[("time", &time)])
            });
        let index = pdf_index.iter().flat_map(|text| text.lines()).map(str::to_owned);
        let notes = last.into_iter().chain(index).collect();
        change(|state| {
            state.paused = paused;
            state.can_pause_ai = can_pause;
            state.ai_notes = notes;
        });
    });
}

/// Offer the newer version that waits, or nothing.
pub fn set_update(label: Option<String>) {
    change(|state| state.update = label);
}

pub fn set_granted(granted: bool) {
    change(|state| state.granted = granted);
}

/// The latest addition to a project's bibliography, and what is still missing.
pub fn set_project_additions(append: Option<ProjectAppendUndo>, open: Vec<ProjectOpenReference>) {
    change(|state| {
        state.append = append;
        state.open = open;
    });
}

/// Show the additions that need review or confirmation.
pub fn ai_additions_label(additions: &AiAdditionState) -> Option<&str> {
    (additions.count > 0).then_some(additions.label.as_str())
}

pub fn set_ai_additions(label: Option<&str>) {
    change(|state| state.ai_additions = label.map(str::to_owned));
}

pub fn remember_preview(
    title: String,
    target: ibis_engine::preview::contract::PreviewTargetRequest,
    library: Option<String>,
) {
    change(|state| {
        state
            .preview
            .retain(|(_, old, file)| old != &target || file != &library);
        state.preview.insert(0, (title, target, library));
        state.preview.truncate(5);
    });
}

fn change(edit: impl FnOnce(&mut State)) {
    let Some((connection, state)) = SHOWN.get() else {
        return;
    };
    let revision = {
        let mut state = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(revision) = state.change(edit) else { return };
        revision
    };
    let connection = connection.clone();
    gtk::glib::spawn_future_local(async move {
        if let Ok(emitter) = SignalEmitter::new(&connection, MENU) {
            let _ = Menu::layout_updated(&emitter, revision, 0).await;
        }
    });
}

type IconPixmap = (i32, i32, Vec<u8>);

struct Item {
    actions: mpsc::UnboundedSender<Action>,
    theme_path: String,
    pixmaps: Vec<IconPixmap>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        crate::application_id()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        crate::word("picker-native-app")
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        if self.theme_path.is_empty() {
            ""
        } else {
            icons::SYMBOLIC_NAME
        }
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> &str {
        &self.theme_path
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<IconPixmap> {
        self.pixmaps.clone()
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU).expect("menu object path")
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.actions.send(Action::Open);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.activate(0, 0);
    }

    fn context_menu(&self, _x: i32, _y: i32) {}
}

struct Menu {
    actions: mpsc::UnboundedSender<Action>,
    state: Arc<Mutex<State>>,
}
type Properties = HashMap<String, OwnedValue>;
type Layout = (i32, Properties, Vec<OwnedValue>);

struct Rows {
    offset: i32,
    entries: Vec<Entry>,
    ids: Vec<i32>,
    /// The ids of what each entry's submenu holds.
    inner: Vec<Vec<i32>>,
    /// The highest id given out, Help's own aside.
    last: i32,
}

impl State {
    fn rows(&self) -> Rows {
        let entries = self.entries();
        let ids = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                if let Entry::Run(Action::CopyRecent(action), _) = entry
                    && let Some((_, id)) = self.recent_ids.iter().find(|(copy, _)| copy == action)
                {
                    return *id;
                }
                self.offset + index as i32 + 1
            })
            .collect();
        let mut last = self.offset + entries.len() as i32;
        let inner = entries
            .iter()
            .map(|entry| match entry {
                // Help never changes, so a press on it counts even while the menu does.
                Entry::Submenu(_, items) if matches!(items.first(), Some(Entry::Run(Action::Help(_), _))) => {
                    (HELP_IDS..).take(items.len()).collect()
                }
                Entry::Submenu(_, items) => {
                    let first = last + 1;
                    last += items.len() as i32;
                    (first..=last).collect()
                }
                _ => Vec::new(),
            })
            .collect();
        Rows {
            offset: self.offset,
            entries,
            ids,
            inner,
            last,
        }
    }
}

impl Menu {
    fn rows(&self) -> Rows {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .rows()
    }

    fn action(&self, id: i32) -> Option<Action> {
        match self.rows().entry(id)? {
            Entry::Run(action, _) => Some(action.clone()),
            _ => None,
        }
    }
}

impl Rows {
    fn entry(&self, id: i32) -> Option<&Entry> {
        if let Some(at) = self.ids.iter().position(|&candidate| candidate == id) {
            return self.entries.get(at);
        }
        self.entries
            .iter()
            .zip(&self.inner)
            .find_map(|(entry, inner)| match entry {
                Entry::Submenu(_, items) => items.get(inner.iter().position(|&candidate| candidate == id)?),
                _ => None,
            })
    }

    fn properties(&self, id: i32, names: &[String]) -> Properties {
        let mut map = HashMap::new();
        let Some(entry) = self.entry(id) else {
            return map;
        };
        let values: Vec<(&str, OwnedValue)> = match entry {
            Entry::Run(_, label) => vec![
                ("label", Str::from(label.as_str()).into()),
                ("enabled", true.into()),
                ("visible", true.into()),
            ],
            Entry::Note(label) => vec![
                ("label", Str::from(label.as_str()).into()),
                ("enabled", false.into()),
                ("visible", true.into()),
            ],
            Entry::Separator => vec![("type", Str::from("separator").into()), ("visible", true.into())],
            Entry::Submenu(label, _) => vec![
                ("label", Str::from(label.as_str()).into()),
                ("enabled", true.into()),
                ("visible", true.into()),
                ("children-display", Str::from("submenu").into()),
            ],
        };
        for (key, value) in values {
            if names.is_empty() || names.iter().any(|name| name == key) {
                map.insert(key.into(), value);
            }
        }
        map
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(&self, parent_id: i32, recursion_depth: i32, property_names: Vec<String>) -> (u32, Layout) {
        let rows = self.rows();
        let mut props = rows.properties(parent_id, &property_names);
        let layout = |id: i32, grandchildren: Vec<OwnedValue>| {
            let child: Layout = (id, rows.properties(id, &property_names), grandchildren);
            Value::new(child).try_to_owned().ok()
        };
        let inner = |at: usize| {
            let ids = rows.inner[at].iter();
            ids.filter_map(|&id| layout(id, Vec::new())).collect::<Vec<_>>()
        };
        let mut children = Vec::new();
        if parent_id == 0 {
            props.insert("children-display".into(), Str::from("submenu").into());
            if recursion_depth != 0 {
                for (index, &id) in rows.ids.iter().enumerate() {
                    let deep = recursion_depth != 1;
                    children.extend(layout(id, if deep { inner(index) } else { Vec::new() }));
                }
            }
        } else if recursion_depth != 0
            && let Some(index) = rows.ids.iter().position(|&id| id == parent_id)
        {
            children = inner(index);
        }
        (rows.offset as u32, (parent_id, props, children))
    }

    fn get_group_properties(&self, ids: Vec<i32>, property_names: Vec<String>) -> Vec<(i32, Properties)> {
        let rows = self.rows();
        ids.into_iter()
            .map(|id| (id, rows.properties(id, &property_names)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        self.rows()
            .properties(id, std::slice::from_ref(&name))
            .remove(&name)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(name))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        if event_id == "clicked"
            && let Some(action) = self.action(id)
        {
            let _ = self.actions.send(action);
        }
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event, value, time) in events {
            self.event(id, &event, value.into(), time);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    #[zbus(out_args("updates_needed", "id_errors"))]
    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }
}

pub async fn start() -> zbus::Result<Option<(Connection, mpsc::UnboundedReceiver<Action>, Option<icons::PanelTheme>)>> {
    let connection = Connection::session().await?;
    let watcher = Proxy::new(&connection, WATCHER, "/StatusNotifierWatcher", WATCHER).await?;
    if !watcher.get_property::<bool>("IsStatusNotifierHostRegistered").await? {
        return Ok(None);
    }
    let (send, receive) = mpsc::unbounded_channel();
    let panel = icons::PanelTheme::export();
    let item = Item {
        actions: send.clone(),
        theme_path: panel.as_ref().map_or("", icons::PanelTheme::path).to_owned(),
        pixmaps: icons::tray_pixmaps(),
    };
    connection.object_server().at(ITEM, item).await?;
    let state = Arc::new(Mutex::new(State::default()));
    connection
        .object_server()
        .at(
            MENU,
            Menu {
                actions: send,
                state: state.clone(),
            },
        )
        .await?;
    let _ = SHOWN.set((connection.clone(), state));
    watcher.call::<_, _, ()>("RegisterStatusNotifierItem", &(ITEM,)).await?;
    Ok(Some((connection, receive, panel)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use TrayLibraryCommand::{Choose, Locate};
    use ibis_core::contract::Language::English;
    use ibis_core::contract::diagnostics::FeedbackKind;
    use ibis_core::contract::picker::{ProjectReferenceAction, ProjectReferenceDecision};

    fn recent(bibliography: bool) -> RecentCopy {
        RecentCopy {
            action: RecentAction {
                id: ibis_core::contract::Fingerprint::of_bytes(b"Vale"),
                bibliography,
            },
            label: if bibliography {
                "Bibliography entry"
            } else {
                "Invented citation"
            }
            .into(),
        }
    }

    #[test]
    fn tray_offers_only_the_current_grant_and_append() {
        let mut state = State::default();
        let actions = |state: &State| {
            state
                .entries()
                .into_iter()
                .filter_map(|entry| match entry {
                    Entry::Run(
                        action @ (Action::AllowPaste | Action::PausePaste(_) | Action::UndoProjectAppend(_)),
                        _,
                    ) => Some(action),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(actions(&state).is_empty());
        state.paste = Some(declaration::tray_paste(English, false));
        assert_eq!(actions(&state), [Action::PausePaste(false)]);
        state.paste = Some(declaration::tray_paste(English, true));
        assert_eq!(actions(&state), [Action::AllowPaste, Action::PausePaste(true)]);
        state.granted = true;
        let append = ProjectAppendUndo {
            file: "atlas.bib".into(),
            project: "Atlas".into(),
            title: "Undo Atlas".into(),
            token: ibis_core::contract::Fingerprint::of_bytes(b"Atlas"),
        };
        state.append = Some(append.clone());
        assert_eq!(
            actions(&state),
            [Action::UndoProjectAppend(append), Action::PausePaste(true)]
        );
        let open = ProjectOpenReference {
            id: ibis_core::contract::Fingerprint::of_bytes(b"invented"),
            title: "Invented title".into(),
            text: "Invented reason".into(),
            actions: vec![ProjectReferenceAction {
                decision: ProjectReferenceDecision::Add,
                label: "Add".into(),
            }],
        };
        state.open = vec![open.clone()];
        let shown = state.entries().into_iter().find_map(|entry| match entry {
            Entry::Submenu(title, entries) if title == open.title => Some(entries),
            _ => None,
        });
        let [Entry::Note(reason), Entry::Run(Action::DecideProject(request), _)] = &shown.unwrap()[..] else {
            panic!("the reason, then what can be done");
        };
        assert_eq!((reason, &request.id), (&open.text, &open.id));
    }

    #[test]
    fn recent_menu_clicks_follow_the_same_delivery_until_cleared() {
        let copies = vec![recent(false), recent(true)];
        let menu = Menu {
            actions: mpsc::unbounded_channel().0,
            state: Arc::new(Mutex::new(State {
                recent: copies.clone(),
                ..State::default()
            })),
        };
        let clicks: Vec<_> = copies
            .iter()
            .map(|copy| {
                let action = Action::CopyRecent(copy.action.clone());
                let id = (1..30).find(|&id| menu.action(id).as_ref() == Some(&action)).unwrap();
                (id, action)
            })
            .collect();
        menu.state.lock().unwrap().change(|state| {
            let mut newer = copies.clone();
            for copy in &mut newer {
                copy.action.id = ibis_core::contract::Fingerprint::of_bytes(b"Bridge");
            }
            state.recent.splice(..0, newer);
        });
        for (id, action) in &clicks {
            assert_eq!(menu.action(*id).as_ref(), Some(action));
        }
        menu.state.lock().unwrap().change(|state| state.recent.clear());
        for (id, _) in clicks {
            assert_eq!(menu.action(id), None);
        }
    }

    #[test]
    fn each_missing_reference_runs_its_own_choices_beside_help() {
        let open = |bytes: &[u8]| ProjectOpenReference {
            id: ibis_core::contract::Fingerprint::of_bytes(bytes),
            title: "Invented title".into(),
            text: "Invented reason".into(),
            actions: vec![ProjectReferenceAction {
                decision: ProjectReferenceDecision::Add,
                label: "Add".into(),
            }],
        };
        let references = [open(b"first"), open(b"second")];
        let menu = Menu {
            actions: mpsc::unbounded_channel().0,
            state: Arc::new(Mutex::new(State {
                open: references.to_vec(),
                ..State::default()
            })),
        };
        let choices = |menu: &Menu| {
            let rows = menu.rows();
            let ids: Vec<i32> = rows.inner.iter().flatten().copied().collect();
            let distinct: std::collections::HashSet<_> = rows.ids.iter().chain(&ids).collect();
            assert_eq!(distinct.len(), rows.ids.len() + ids.len());
            ids.into_iter()
                .filter_map(|id| Some((id, menu.action(id)?)))
                .collect::<Vec<_>>()
        };
        let shown = choices(&menu);
        let decided: Vec<_> = shown
            .iter()
            .filter_map(|(_, action)| match action {
                Action::DecideProject(request) => Some(&request.id),
                _ => None,
            })
            .collect();
        assert_eq!(decided, [&references[0].id, &references[1].id]);
        assert!(shown.iter().any(|(_, action)| matches!(action, Action::Help(_))));
        // A press on the menu from before the first one went does not reach the second.
        menu.state.lock().unwrap().change(|state| drop(state.open.remove(0)));
        for (id, action) in shown {
            match action {
                Action::Help(_) => assert_eq!(menu.action(id), Some(action)),
                _ => assert_eq!(menu.action(id), None),
            }
        }
        assert_eq!(
            choices(&menu)
                .iter()
                .filter(|(_, action)| matches!(action, Action::DecideProject(_)))
                .count(),
            1
        );
    }

    #[test]
    fn stale_dbus_click_cannot_undo_a_new_append_in_the_same_row() {
        let append = |bytes: &[u8]| ProjectAppendUndo {
            file: "atlas.bib".into(),
            project: "Atlas".into(),
            title: "Undo Atlas".into(),
            token: ibis_core::contract::Fingerprint::of_bytes(bytes),
        };
        let menu = Menu {
            actions: mpsc::unbounded_channel().0,
            state: Arc::new(Mutex::new(State {
                append: Some(append(b"first")),
                ..State::default()
            })),
        };
        let undo = |id| matches!(menu.action(id), Some(Action::UndoProjectAppend(_)));
        let first = (1..30).find(|&id| undo(id)).unwrap();
        let second = append(b"second");
        menu.state
            .lock()
            .unwrap()
            .change(|state| state.append = Some(second.clone()));
        assert_eq!(menu.action(first), None);
        assert_eq!(
            menu.action(menu.rows().offset + first),
            Some(Action::UndoProjectAppend(second))
        );
    }

    #[test]
    fn localized_tray_layout_keeps_nonempty_groups() {
        use ibis_core::contract::Language;

        let cases = [
            (Language::English, "Open Ibis", "Help", "Report a Problem…"),
            (Language::Arabic, "افتح Ibis", "المساعدة", "أبلغ عن مشكلة…"),
            (Language::ChineseSimplified, "打开 Ibis", "帮助", "报告问题…"),
            (Language::Spanish, "Abrir Ibis", "Ayuda", "Informar de un problema…"),
            (Language::Japanese, "Ibisを開く", "ヘルプ", "問題を報告…"),
        ];
        fn label(props: &Properties) -> Option<&str> {
            props.get("label").and_then(|value| <&str>::try_from(value).ok())
        }
        let is_separator =
            |props: &Properties| props.get("type").and_then(|value| <&str>::try_from(value).ok()) == Some("separator");
        for (language, open, help, report) in cases {
            let _speaking = crate::catalogue::speak(language);
            for populated in [false, true] {
                let mut state = State::default();
                if populated {
                    state.recent = vec![recent(false), recent(true)];
                    state.can_pause_ai = true;
                    state.paste = Some(declaration::tray_paste(language, true));
                    state.ai_additions = Some("Invented addition".into());
                }
                let (actions, _) = mpsc::unbounded_channel();
                let menu = Menu {
                    actions,
                    state: Arc::new(Mutex::new(state)),
                };
                let (_, (_, _, rows)) = menu.get_layout(0, -1, Vec::new());
                let rows = rows
                    .into_iter()
                    .map(|row| Layout::try_from(row).unwrap())
                    .collect::<Vec<_>>();
                assert!(
                    rows.split(|(_, props, _)| is_separator(props))
                        .all(|group| !group.is_empty()),
                    "{language:?}, populated={populated}"
                );
                assert_eq!(label(&rows[0].1), Some(open));
                if populated {
                    for bibliography in [false, true] {
                        let copy = recent(bibliography);
                        let (id, _, _) = rows
                            .iter()
                            .find(|(_, props, _)| label(props) == Some(copy.label.as_str()))
                            .unwrap();
                        assert_eq!(menu.action(*id), Some(Action::CopyRecent(copy.action)));
                    }
                }

                let (_, _, children) = rows.iter().find(|(_, props, _)| label(props) == Some(help)).unwrap();
                let mut previous_was_separator = false;
                let mut found_report = false;
                for child in children {
                    let (id, props, _) = Layout::try_from(child.try_clone().unwrap()).unwrap();
                    if matches!(
                        menu.action(id),
                        Some(Action::Help(HelpCommand::Feedback {
                            form: FeedbackKind::Problem,
                            ..
                        }))
                    ) {
                        assert!(previous_was_separator, "{language:?}: missing Help group separator");
                        assert_eq!(label(&props), Some(report));
                        found_report = true;
                    }
                    previous_was_separator = is_separator(&props);
                }
                assert!(found_report, "{language:?}: missing Report a Problem");
            }
        }
    }

    struct Watcher;

    #[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
    impl Watcher {
        #[zbus(property)]
        fn is_status_notifier_host_registered(&self) -> bool {
            true
        }

        fn register_status_notifier_item(&self, path: &str) {
            assert_eq!(path, ITEM);
        }
    }

    #[gtk::test]
    #[ignore = "requires a disposable session bus"]
    fn tray_host_reads_and_runs_the_picker_actions() {
        icons::register();
        gtk::glib::MainContext::default().block_on(async {
            let host = zbus::connection::Builder::session()
                .unwrap()
                .name(WATCHER)
                .unwrap()
                .serve_at("/StatusNotifierWatcher", Watcher)
                .unwrap()
                .build()
                .await
                .unwrap();
            let (item, mut actions, theme) = start().await.unwrap().unwrap();
            let theme = theme.unwrap();
            let owner = item.unique_name().unwrap().as_str();
            let item_proxy = Proxy::new(&host, owner, ITEM, "org.kde.StatusNotifierItem")
                .await
                .unwrap();
            let name: String = item_proxy.get_property("IconName").await.unwrap();
            let path: String = item_proxy.get_property("IconThemePath").await.unwrap();
            assert_eq!(name, icons::SYMBOLIC_NAME);
            assert_eq!(path, theme.path());
            let pixmaps: Vec<IconPixmap> = item_proxy.get_property("IconPixmap").await.unwrap();
            assert_eq!(pixmaps.len(), 5);
            for ((width, height, argb), size) in pixmaps.into_iter().zip([16, 22, 24, 32, 48]) {
                assert_eq!(
                    (width, height, argb.len()),
                    (size, size, size as usize * size as usize * 4)
                );
                assert_eq!(argb[0], 0);
                assert!(
                    argb.as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| pixel[0] == 255 && pixel[1] > pixel[2])
                );
            }
            let menu: OwnedObjectPath = item_proxy.get_property("Menu").await.unwrap();
            let menu_proxy = Proxy::new(&host, owner, menu.as_str(), "com.canonical.dbusmenu")
                .await
                .unwrap();
            item_proxy.call::<_, _, ()>("Activate", &(0i32, 0i32)).await.unwrap();
            assert!(matches!(actions.try_recv(), Ok(Action::Open)));
            // The library line only reads; each command runs its action.
            for (id, expected) in [
                (1i32, Some(Action::Open)),
                (2, Some(Action::SearchFromScreen)),
                (3, Some(Action::IbisWindow)),
                (4, Some(Action::OpenPreview)),
                (5, Some(Action::AddReference)),
                (8, None),
                (9, Some(Action::Library(Choose, None))),
                (11, Some(Action::Settings)),
                (13, None),
                (15, Some(Action::Quit)),
            ] {
                menu_proxy
                    .call::<_, _, ()>("Event", &(id, "clicked", Value::new(0i32), 0u32))
                    .await
                    .unwrap();
                assert_eq!(actions.try_recv().ok(), expected, "item {id}");
            }
            // Help is one submenu, laid out as the engine declares it for every system.
            let (_, (_, _, help)): (u32, Layout) = menu_proxy
                .call("GetLayout", &(13i32, -1i32, Vec::<String>::new()))
                .await
                .unwrap();
            assert_eq!(help.len(), help_entries().len());
            let report = help_entries()
                .iter()
                .position(|entry| {
                    matches!(
                        entry,
                        Entry::Run(
                            Action::Help(HelpCommand::Feedback {
                                form: FeedbackKind::Problem,
                                ..
                            }),
                            _
                        )
                    )
                })
                .unwrap() as i32;
            menu_proxy
                .call::<_, _, ()>("Event", &(HELP_IDS + report, "clicked", Value::new(0i32), 0u32))
                .await
                .unwrap();
            assert!(matches!(
                actions.try_recv(),
                Ok(Action::Help(HelpCommand::Feedback {
                    form: FeedbackKind::Problem,
                    ..
                }))
            ));
            let label = |id: i32| {
                let menu_proxy = menu_proxy.clone();
                async move {
                    let value: OwnedValue = menu_proxy.call("GetProperty", &(id, "label")).await.unwrap();
                    String::try_from(value).unwrap()
                }
            };
            assert_eq!(label(8).await, crate::word("library-none-chosen"));
            set_shortcut(Some("Shift+Ctrl+Y"));
            let ready = declaration::tray_library(English, Some("Invented Library"), Some("/invented.bib"), None, None);
            let open = ready.actions[0].label.clone();
            opened(ready, None);
            let (offset, _): (u32, Layout) = menu_proxy
                .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
                .await
                .unwrap();
            let offset = offset as i32;
            assert!(label(offset + 1).await.contains("Shift+Ctrl+Y"));
            assert_eq!(label(offset + 8).await, "Invented Library");
            assert_eq!(label(offset + 9).await, open);
            // A moved library offers to find it, as the Mac's status menu does.
            opened(
                declaration::tray_library(
                    English,
                    Some("invented.bib"),
                    Some("/invented.bib"),
                    Some("invented.bib was moved"),
                    Some(ibis_core::contract::picker::PickerFix::LocateLibrary),
                ),
                None,
            );
            let (offset, _): (u32, Layout) = menu_proxy
                .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
                .await
                .unwrap();
            let offset = offset as i32;
            assert_eq!(label(offset + 8).await, "invented.bib was moved");
            assert!(label(offset + 9).await.contains("invented.bib"));
            menu_proxy
                .call::<_, _, ()>("Event", &(offset + 9, "clicked", Value::new(0i32), 0u32))
                .await
                .unwrap();
            assert_eq!(
                actions.try_recv().ok(),
                Some(Action::Library(Locate, Some("/invented.bib".into())))
            );
        });
    }
}
