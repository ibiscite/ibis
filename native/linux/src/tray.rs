//! Export the desktop's standard tray item and its three application actions.
use std::collections::HashMap;
use tokio::sync::mpsc;
use zbus::{
    Connection, Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Str, Value},
};

use crate::icons;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    Settings,
    Quit,
}

impl Action {
    const ITEMS: [(Self, &str); 3] = [
        (Self::Open, "app-tray-open"),
        (Self::Settings, "app-tray-settings"),
        (Self::Quit, "picker-native-quit"),
    ];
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

struct Menu(mpsc::UnboundedSender<Action>);
type Properties = HashMap<String, OwnedValue>;
type Layout = (i32, Properties, Vec<OwnedValue>);

impl Menu {
    fn action(id: i32) -> Option<(Action, &'static str)> {
        usize::try_from(id)
            .ok()?
            .checked_sub(1)
            .and_then(|index| Action::ITEMS.get(index))
            .copied()
    }

    fn properties(id: i32, names: &[String]) -> Properties {
        let mut map = HashMap::new();
        if let Some((_, label)) = Self::action(id) {
            for (key, value) in [
                ("label", Str::from(crate::word(label)).into()),
                ("enabled", true.into()),
                ("visible", true.into()),
            ] {
                if names.is_empty() || names.iter().any(|name| name == key) {
                    map.insert(key.into(), value);
                }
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
        let mut props = Self::properties(parent_id, &property_names);
        let mut children = Vec::new();
        if parent_id == 0 {
            props.insert("children-display".into(), Str::from("submenu").into());
            if recursion_depth != 0 {
                for id in 1..=Action::ITEMS.len() as i32 {
                    let child: Layout = (id, Self::properties(id, &property_names), Vec::new());
                    if let Ok(value) = Value::new(child).try_to_owned() {
                        children.push(value);
                    }
                }
            }
        }
        (1, (parent_id, props, children))
    }

    fn get_group_properties(&self, ids: Vec<i32>, property_names: Vec<String>) -> Vec<(i32, Properties)> {
        ids.into_iter()
            .map(|id| (id, Self::properties(id, &property_names)))
            .collect()
    }

    fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
        Self::properties(id, std::slice::from_ref(&name))
            .remove(&name)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(name))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        if event_id == "clicked"
            && let Some((action, _)) = Self::action(id)
        {
            let _ = self.0.send(action);
        }
    }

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
    connection.object_server().at(MENU, Menu(send)).await?;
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
            assert_eq!(children.len(), 3);
            item_proxy.call::<_, _, ()>("Activate", &(0i32, 0i32)).await.unwrap();
            assert!(matches!(actions.try_recv(), Ok(Action::Open)));
            for id in [2i32, 3i32] {
                menu_proxy
                    .call::<_, _, ()>("Event", &(id, "clicked", Value::new(0i32), 0u32))
                    .await
                    .unwrap();
                assert!(matches!(
                    (id, actions.try_recv()),
                    (2, Ok(Action::Settings)) | (3, Ok(Action::Quit))
                ));
            }
        });
    }
}
