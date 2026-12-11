//! Export the desktop's standard tray item and its menu, laid out as the Mac's menu bar menu.
use ibis_core::contract::system_actions::AiAdditionState;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc;
use zbus::{
    Connection, Proxy,
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, OwnedValue, Str, Value},
};

use crate::icons;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    ChooseLibrary,
    /// Find a library file that moved, starting where it was.
    LocateLibrary,
    OpenLibrary,
    /// The Ibis window, for jobs that take minutes.
    IbisWindow,
    Settings,
    About,
    CopyDiagnostics,
    /// Pause or resume every AI app's access.
    PauseAi(bool),
    /// Copy one of the recent citations again.
    CopyRecent(usize),
    ReviewAiAdditions,
    Quit,
}

/// What the menu shows that changes while Ibis runs.
#[derive(Default)]
struct State {
    revision: u32,
    /// The live opening shortcut, as the desktop names it.
    shortcut: Option<String>,
    /// The library the picker opened, or none yet.
    library: Option<Library>,
    /// Whether AI access is paused, once Settings have been read.
    paused: Option<bool>,
    /// The engine's latest delivered citations, newest first: what the menu shows and what it copies.
    recent: Vec<(String, String)>,
    ai_additions: Option<String>,
}

/// The library line and its way out, as the Mac's status menu shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Library {
    Ready {
        name: String,
        opens: bool,
    },
    /// What went wrong, and the name to find when the file moved.
    Problem {
        text: String,
        missing: Option<String>,
    },
}

enum Entry {
    Run(Action, String),
    Note(String),
    Separator,
}

impl State {
    /// The menu in the Mac's order: open, the library, then Settings, About, Copy Diagnostics and Quit.
    fn entries(&self) -> Vec<Entry> {
        let word = crate::word;
        let open = match &self.shortcut {
            Some(shortcut) => crate::catalogue::text("app-tray-open-shortcut", None, &[("shortcut", shortcut)])
                .unwrap_or_else(|| word("app-tray-open")),
            None => word("app-tray-open"),
        };
        let mut entries = vec![
            Entry::Run(Action::Open, open),
            Entry::Run(Action::IbisWindow, word("home-open")),
        ];
        if let Some(label) = &self.ai_additions {
            entries.push(Entry::Run(Action::ReviewAiAdditions, label.clone()));
        }
        if !self.recent.is_empty() {
            entries.push(Entry::Separator);
            entries.push(Entry::Note(word("picker-tray-recent-citations")));
            for (index, (label, _)) in self.recent.iter().enumerate() {
                let shown: String = label.chars().take(RECENT_WIDTH).collect();
                let shown = if label.chars().count() > RECENT_WIDTH {
                    format!("{shown}…")
                } else {
                    shown
                };
                entries.push(Entry::Run(Action::CopyRecent(index), shown));
            }
        }
        entries.extend([Entry::Separator, Entry::Note(word("app-tray-library"))]);
        match &self.library {
            None => entries.push(Entry::Note(word("app-tray-no-library"))),
            Some(Library::Ready { name, opens }) => {
                entries.push(Entry::Note(name.clone()));
                if *opens {
                    entries.push(Entry::Run(Action::OpenLibrary, word("picker-native-open-library")));
                }
            }
            Some(Library::Problem { text, missing }) => {
                entries.push(Entry::Note(text.clone()));
                if let Some(name) = missing {
                    let find = crate::catalogue::text("picker-native-find-library", None, &[("name", name)])
                        .unwrap_or_else(|| word("picker-native-find-library"));
                    entries.push(Entry::Run(Action::LocateLibrary, find));
                }
            }
        }
        entries.extend([
            Entry::Run(Action::ChooseLibrary, word("app-tray-choose")),
            Entry::Separator,
            Entry::Run(Action::Settings, word("app-tray-settings")),
        ]);
        if let Some(paused) = self.paused {
            let label = word(if paused {
                "settings-resume-ai"
            } else {
                "settings-pause-ai"
            });
            entries.push(Entry::Run(Action::PauseAi(!paused), label));
        }
        entries.extend([
            Entry::Run(Action::About, word("settings-about")),
            Entry::Run(Action::CopyDiagnostics, word("picker-native-copy-diagnostics")),
            Entry::Separator,
            Entry::Run(Action::Quit, word("picker-native-quit")),
        ]);
        entries
    }
}

static SHOWN: OnceLock<(Connection, Arc<Mutex<State>>)> = OnceLock::new();

/// Show the live shortcut beside Open Ibis.
pub fn set_shortcut(shortcut: Option<&str>) {
    change(|state| state.shortcut = shortcut.map(str::to_owned));
}

/// Show the library the picker opened.
pub fn set_library(library: Option<Library>) {
    change(|state| state.library = library);
}

/// Offer Pause or Resume as AI access now stands.
pub fn set_paused(paused: bool) {
    change(|state| state.paused = Some(paused));
}

/// Show the additions that need review or confirmation.
pub fn set_ai_additions(additions: &AiAdditionState) {
    let label = if additions.count > 0 {
        Some(additions.label.clone())
    } else if additions.confirmation.is_some() {
        Some(crate::word("ai-add-review"))
    } else {
        None
    };
    change(|state| state.ai_additions = label);
}

/// The engine's recent citations, as Settings last read them.
pub fn set_recent(recent: &[ibis_core::contract::picker::PickerRecentCitation]) {
    change(|state| {
        state.recent = recent
            .iter()
            .map(|citation| (citation.label.clone(), citation.text.clone()))
            .collect()
    });
}

/// The recent citation at that place, to copy again.
pub fn recent(index: usize) -> Option<String> {
    let (_, state) = SHOWN.get()?;
    let state = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    state.recent.get(index).map(|(_, text)| text.clone())
}

const RECENT_WIDTH: usize = 60;

fn change(edit: impl FnOnce(&mut State)) {
    let Some((connection, state)) = SHOWN.get() else {
        return;
    };
    let revision = {
        let mut state = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let snapshot = |state: &State| {
            (
                state.shortcut.clone(),
                state.library.clone(),
                state.paused,
                state.recent.clone(),
                state.ai_additions.clone(),
            )
        };
        let before = snapshot(&state);
        edit(&mut state);
        if before == snapshot(&state) {
            return;
        }
        state.revision += 1;
        state.revision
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

impl Menu {
    fn entries(&self) -> (u32, Vec<Entry>) {
        let state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (state.revision, state.entries())
    }

    /// Item ids count from 1; 0 is the menu itself.
    fn properties(&self, id: i32, names: &[String]) -> Properties {
        let (_, entries) = self.entries();
        let mut map = HashMap::new();
        let Some(entry) = usize::try_from(id)
            .ok()
            .and_then(|id| id.checked_sub(1))
            .and_then(|index| entries.get(index))
        else {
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
        };
        for (key, value) in values {
            if names.is_empty() || names.iter().any(|name| name == key) {
                map.insert(key.into(), value);
            }
        }
        map
    }

    fn action(&self, id: i32) -> Option<Action> {
        let (_, entries) = self.entries();
        match usize::try_from(id)
            .ok()?
            .checked_sub(1)
            .and_then(|index| entries.into_iter().nth(index))?
        {
            Entry::Run(action, _) => Some(action),
            _ => None,
        }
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
        let (revision, entries) = self.entries();
        let mut props = self.properties(parent_id, &property_names);
        let mut children = Vec::new();
        if parent_id == 0 {
            props.insert("children-display".into(), Str::from("submenu").into());
            if recursion_depth != 0 {
                for id in 1..=entries.len() as i32 {
                    let child: Layout = (id, self.properties(id, &property_names), Vec::new());
                    if let Ok(value) = Value::new(child).try_to_owned() {
                        children.push(value);
                    }
                }
            }
        }
        (revision, (parent_id, props, children))
    }

    fn get_group_properties(&self, ids: Vec<i32>, property_names: Vec<String>) -> Vec<(i32, Properties)> {
        ids.into_iter()
            .map(|id| (id, self.properties(id, &property_names)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        self.properties(id, std::slice::from_ref(&name))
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
            let (_, (id, _, children)): (u32, Layout) = menu_proxy
                .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
                .await
                .unwrap();
            assert_eq!(id, 0);
            assert_eq!(children.len(), 12);
            item_proxy.call::<_, _, ()>("Activate", &(0i32, 0i32)).await.unwrap();
            assert!(matches!(actions.try_recv(), Ok(Action::Open)));
            // The library line only reads; each command runs its action.
            for (id, expected) in [
                (1i32, Some(Action::Open)),
                (2, Some(Action::IbisWindow)),
                (5, None),
                (6, Some(Action::ChooseLibrary)),
                (8, Some(Action::Settings)),
                (9, Some(Action::About)),
                (10, Some(Action::CopyDiagnostics)),
                (12, Some(Action::Quit)),
            ] {
                menu_proxy
                    .call::<_, _, ()>("Event", &(id, "clicked", Value::new(0i32), 0u32))
                    .await
                    .unwrap();
                assert_eq!(actions.try_recv().ok(), expected, "item {id}");
            }
            let label = |id: i32| {
                let menu_proxy = menu_proxy.clone();
                async move {
                    let value: OwnedValue = menu_proxy.call("GetProperty", &(id, "label")).await.unwrap();
                    String::try_from(value).unwrap()
                }
            };
            assert_eq!(label(5).await, crate::word("app-tray-no-library"));
            set_shortcut(Some("Shift+Ctrl+Y"));
            set_library(Some(Library::Ready {
                name: "Invented Library".into(),
                opens: true,
            }));
            assert!(label(1).await.contains("Shift+Ctrl+Y"));
            assert_eq!(label(5).await, "Invented Library");
            assert_eq!(label(6).await, crate::word("picker-native-open-library"));
            // A moved library offers to find it, as the Mac's status menu does.
            set_library(Some(Library::Problem {
                text: "invented.bib was moved".into(),
                missing: Some("invented.bib".into()),
            }));
            assert_eq!(label(5).await, "invented.bib was moved");
            assert!(label(6).await.contains("invented.bib"));
            menu_proxy
                .call::<_, _, ()>("Event", &(6i32, "clicked", Value::new(0i32), 0u32))
                .await
                .unwrap();
            assert_eq!(actions.try_recv().ok(), Some(Action::LocateLibrary));
        });
    }
}
