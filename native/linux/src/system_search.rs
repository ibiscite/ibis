//! Desktop providers share the picker daemon and the device's library grants.
//! Only opaque reference selectors cross the session bus.
use crate::{design, engine, icons, word, word_with};
use adw::prelude::*;
use gtk::{gio, glib};
use ibis_core::contract::system_actions::{
    DesktopRow, SpotlightChangeRequest, SpotlightLibrary, SystemAction, SystemActionRequest, SystemActionResult,
};
use ibis_engine::{catalogue, shell_methods};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const INTERFACES: &str = r#"<node>
  <interface name="org.gnome.Shell.SearchProvider2">
    <method name="GetInitialResultSet">
      <arg type="as" name="terms" direction="in"/>
      <arg type="as" name="results" direction="out"/>
    </method>
    <method name="GetSubsearchResultSet">
      <arg type="as" name="previous_results" direction="in"/>
      <arg type="as" name="terms" direction="in"/>
      <arg type="as" name="results" direction="out"/>
    </method>
    <method name="GetResultMetas">
      <arg type="as" name="identifiers" direction="in"/>
      <arg type="aa{sv}" name="metas" direction="out"/>
    </method>
    <method name="ActivateResult">
      <arg type="s" name="identifier" direction="in"/>
      <arg type="as" name="terms" direction="in"/>
      <arg type="u" name="timestamp" direction="in"/>
    </method>
    <method name="LaunchSearch">
      <arg type="as" name="terms" direction="in"/>
      <arg type="u" name="timestamp" direction="in"/>
    </method>
  </interface>
  <interface name="org.kde.krunner1">
    <method name="Actions"><arg type="a(sss)" direction="out"/></method>
    <method name="Match">
      <arg type="s" direction="in"/>
      <arg type="a(sssida{sv})" direction="out"/>
    </method>
    <method name="SetActivationToken"><arg type="s" direction="in"/></method>
    <method name="Run"><arg type="s" direction="in"/><arg type="s" direction="in"/></method>
  </interface>
</node>"#;

type Open = Rc<dyn Fn(String, Option<String>)>;

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

pub fn on_open(open: impl Fn(String, Option<String>) + 'static) {
    OPEN.with(|slot| slot.replace(Some(Rc::new(open))));
}

pub fn open(query: String, token: Option<String>) {
    if let Some(open) = OPEN.with(|slot| slot.borrow().clone()) {
        open(query, token);
    }
}

async fn system(action: SystemAction) -> Option<SystemActionResult> {
    engine::system_call(move |stream| {
        stream.call::<shell_methods::SystemAction>(&SystemActionRequest {
            action,
            language: catalogue::language(),
            file: None,
        })
    })
    .await
    .ok()
}

async fn rows(action: SystemAction) -> Vec<DesktopRow> {
    match system(action).await {
        Some(SystemActionResult::DesktopResults { rows }) => rows,
        _ => Vec::new(),
    }
}

async fn find(query: String) -> Vec<DesktopRow> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.chars().count() < 2 {
        return Vec::new();
    }
    let mut hits = rows(SystemAction::DesktopSearch { query }).await;
    hits.truncate(5);
    hits
}

// Re-resolve even a warm selection. A removed or disabled result must never
// turn into free text, a command, or a similarly titled reference.
async fn activate(id: String, token: Option<String>) {
    if let Some(SystemActionResult::Text { text }) = system(SystemAction::SpotlightOpen { id }).await {
        open(text, token);
    }
}

fn icon(row: &DesktopRow) -> &'static str {
    icons::type_icon(row.kind, row.item_type.as_deref())
}

/// Export both interfaces before GApplication acquires its bus name.
pub fn register(app: &gio::Application, connection: &gio::DBusConnection, object_path: &str) {
    let node = gio::DBusNodeInfo::for_xml(INTERFACES).expect("search interfaces");
    let path = format!("{object_path}/search");
    for interface in node.interfaces() {
        let app = app.downgrade();
        let token = RefCell::new(None);
        let registered = connection
            .register_object(&path, interface)
            .method_call(move |_, sender, _, _, method, parameters, invocation| {
                let hold = app.upgrade().map(|app| app.hold());
                if method == "SetActivationToken" {
                    token.replace(Some((sender.map(str::to_owned), parameters.child_get::<String>(0))));
                    invocation.return_value(None);
                    return;
                }
                let startup = (method == "Run")
                    .then(|| token.take())
                    .flatten()
                    .filter(|(owner, _)| owner.as_deref() == sender)
                    .map(|(_, token)| token);
                let method = method.to_owned();
                glib::spawn_future_local(async move {
                    let _hold = hold;
                    let terms = |index| parameters.child_get::<Vec<String>>(index).join(" ");
                    let answer = match method.as_str() {
                        "GetInitialResultSet" | "GetSubsearchResultSet" => {
                            let query = terms(usize::from(method == "GetSubsearchResultSet"));
                            let ids: Vec<_> = find(query).await.into_iter().map(|row| row.id).collect();
                            (ids,).to_variant()
                        }
                        "GetResultMetas" => {
                            let ids = parameters.child_get(0);
                            let hits = rows(SystemAction::DesktopReferences { ids }).await;
                            let metas: Vec<_> = hits
                                .iter()
                                .map(|row| {
                                    HashMap::from([
                                        ("id", row.id.to_variant()),
                                        ("name", row.title.to_variant()),
                                        ("description", row.full_byline.to_variant()),
                                        ("gicon", icon(row).to_variant()),
                                    ])
                                })
                                .collect();
                            (metas,).to_variant()
                        }
                        "LaunchSearch" => {
                            open(terms(0), None);
                            ().to_variant()
                        }
                        "Actions" => (Vec::<(String, String, String)>::new(),).to_variant(),
                        "Match" => {
                            let hits = find(parameters.child_get(0)).await;
                            let matches: Vec<_> = hits
                                .iter()
                                .enumerate()
                                .map(|(index, row)| {
                                    (
                                        row.id.clone(),
                                        &row.title,
                                        icon(row),
                                        30i32,
                                        0.9 - index as f64 * 0.1,
                                        HashMap::from([("subtext", row.full_byline.to_variant())]),
                                    )
                                })
                                .collect();
                            (matches,).to_variant()
                        }
                        "ActivateResult" | "Run" => {
                            if method == "ActivateResult" || parameters.child_get::<String>(1).is_empty() {
                                activate(parameters.child_get(0), startup).await;
                            }
                            ().to_variant()
                        }
                        _ => return invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", &method),
                    };
                    invocation.return_value(Some(&answer));
                });
            })
            .build();
        if let Err(error) = registered {
            eprintln!("ibis-gtk: {error}");
        }
    }
}

/// Walker's dmenu mode takes plain lines. Keep the selected ID in Ibis and
/// distinguish even identical display strings by their original position.
pub fn walker(app: &gio::Application) {
    let hold = app.hold();
    glib::spawn_future_local(async move {
        let _hold = hold;
        if let Some(id) = choose().await {
            activate(id, None).await;
        }
    });
}

async fn choose() -> Option<String> {
    let query = menu("--inputonly", "picker-native-search-hint", None).await?;
    let hits = find(query).await;
    if hits.is_empty() {
        let _ = menu("--nosearch", "picker-native-app", Some(word("picker-no-matches"))).await;
        return None;
    }
    let lines: Vec<_> = hits
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let line = format!("{}. {}  {}", i + 1, row.title, row.full_byline);
            line.trim_end().replace(['\r', '\n'], " ")
        })
        .collect();
    let choice = menu("--nosearch", "picker-native-app", Some(lines.join("\n"))).await?;
    let index = lines.iter().position(|line| line == &choice)?;
    Some(hits[index].id.clone())
}

async fn menu(mode: &str, prompt: &str, input: Option<String>) -> Option<String> {
    let mut flags = gio::SubprocessFlags::STDOUT_PIPE;
    if input.is_some() {
        flags |= gio::SubprocessFlags::STDIN_PIPE;
    }
    let prompt = word(prompt);
    let args = ["walker", "--dmenu", mode, "--placeholder", &prompt];
    let walker = gio::Subprocess::newv(&args.map(std::ffi::OsStr::new), flags).ok()?;
    let (output, _) = walker.communicate_utf8_future(input).await.ok()?;
    let choice = output?.trim().to_owned();
    (walker.is_successful() && !choice.is_empty()).then_some(choice)
}

/// The picker inclusion switch is independent of disclosure to other apps.
pub struct Grants {
    pub group: gtk::Box,
    revision: std::cell::Cell<u64>,
    rows: RefCell<Vec<(ibis_core::contract::LibraryId, adw::SwitchRow)>>,
}

impl Grants {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            group: gtk::Box::new(gtk::Orientation::Vertical, 0),
            revision: Default::default(),
            rows: Default::default(),
        })
    }

    pub fn refresh(self: &Rc<Self>) {
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        let grants = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = system(SystemAction::SpotlightLibraries {}).await;
            if let Some(grants) = grants.upgrade().filter(|g| g.revision.get() == revision) {
                grants.show(match result {
                    Some(SystemActionResult::SpotlightLibraries { libraries }) => libraries,
                    _ => Vec::new(),
                });
            }
        });
    }

    pub(crate) fn show(&self, libraries: Vec<SpotlightLibrary>) {
        let title = |library: &SpotlightLibrary| word_with("picker-desktop-search-library", &[("name", &library.name)]);
        let mut rows = self.rows.borrow_mut();
        // Saving a switch also sends a Settings reply. Keep the focused switch when it already agrees.
        if rows.len() == libraries.len()
            && rows.iter().zip(&libraries).all(|((id, row), library)| {
                *id == library.id && row.title() == title(library) && row.is_active() == library.enabled
            })
        {
            return;
        }
        rows.clear();
        if let Some(previous) = self.group.first_child() {
            self.group.remove(&previous);
        }
        if libraries.is_empty() {
            return;
        }
        let section = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .margin_top(design::GAP_GROUP)
            .build();
        for library in libraries {
            let row = adw::SwitchRow::builder()
                .title(title(&library))
                .use_markup(false)
                .active(library.enabled)
                .build();
            rows.push((library.id.clone(), row.clone()));
            row.connect_active_notify(move |row| {
                if !row.is_sensitive() {
                    return;
                }
                let focused = row.has_focus();
                row.set_sensitive(false);
                // GTK may move focus to a neighbouring link. Respect a subsequent Tab.
                let fallback = row.root().and_then(|root| root.focus());
                let request = SpotlightChangeRequest {
                    library: library.id.clone(),
                    enabled: row.is_active(),
                };
                let row = row.clone();
                glib::spawn_future_local(async move {
                    if let Err(error) =
                        engine::system_call(move |stream| stream.call::<shell_methods::SpotlightChange>(&request)).await
                    {
                        row.set_active(!row.is_active());
                        row.set_subtitle(&error);
                    } else {
                        row.set_subtitle("");
                    }
                    row.set_sensitive(true);
                    if focused && row.is_mapped() && row.root().is_some_and(|root| root.focus() == fallback) {
                        row.grab_focus();
                    }
                });
            });
            section.append(&row);
        }
        self.group.append(&section);
    }
}

#[cfg(test)]
mod tests;
