//! Find references from GNOME Shell's search. The overview asks over D-Bus,
//! which starts Ibis as a windowless service when it is not running, and gets the command line's search over the libraries
//! chosen in the app, served by the warm engine. Choosing a result opens the picker on that
//! reference, so Enter cites it where the person was writing.
use gtk::gio;
use gtk::glib;
use gtk::glib::prelude::*;
use gtk::prelude::*;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The interface GNOME Shell calls (SearchProvider2).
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
</node>"#;

/// The object GNOME Shell calls, under the application's own path; the
/// package's search provider file names it.
pub const OBJECT: &str = "/search";
/// System search shows a handful per app; more would crowd other apps out.
const LIMIT: usize = 5;
/// One letter matches nearly everything and costs a search per keystroke.
const SHORTEST: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub byline: String,
    /// What the picker is opened with: the citation key, which finds this
    /// reference first, or else its title.
    pub query: String,
}

type Open = Rc<dyn Fn(String)>;

struct Search {
    app: glib::WeakRef<adw::Application>,
    icon: String,
    /// The hits behind the identifiers handed out, for their details and opening.
    seen: RefCell<HashMap<String, Hit>>,
}

thread_local! {
    /// What choosing a result does, once the app has started.
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

/// Answer the overview's search at `{object_path}/search`. GApplication
/// calls this while it registers on the session bus, before it takes its
/// name, so a search that starts Ibis finds the object already there.
pub fn register(app: &adw::Application, connection: &gio::DBusConnection, object_path: &str) {
    let Ok(node) = gio::DBusNodeInfo::for_xml(INTERFACES) else {
        return;
    };
    let search = Rc::new(Search {
        app: app.downgrade(),
        icon: app.application_id().map(|id| id.to_string()).unwrap_or_default(),
        seen: RefCell::default(),
    });
    let path = format!("{}{OBJECT}", object_path.trim_end_matches('/'));
    for interface in node.interfaces() {
        let search = Rc::clone(&search);
        let registered = connection
            .register_object(&path, interface)
            .method_call(move |_, _, _, interface, method, parameters, invocation| {
                search.call(interface.unwrap_or_default(), method, parameters, invocation);
            })
            .build();
        if let Err(error) = registered {
            eprintln!("ibis-gtk: system search is unavailable: {error}");
        }
    }
}

/// Open the picker on a chosen result's search.
pub fn on_open(open: impl Fn(String) + 'static) {
    OPEN.with(|slot| slot.replace(Some(Rc::new(open))));
}

fn open(query: String) {
    if let Some(open) = OPEN.with(|slot| slot.borrow().clone()) {
        open(query);
    }
}

impl Search {
    fn call(
        self: &Rc<Self>,
        interface: &str,
        method: &str,
        parameters: glib::Variant,
        invocation: gio::DBusMethodInvocation,
    ) {
        let terms = |index: usize| {
            parameters
                .child_value(index)
                .get::<Vec<String>>()
                .unwrap_or_default()
                .join(" ")
        };
        match (interface, method) {
            (_, "GetInitialResultSet") => self.find(terms(0), invocation, |hits| {
                (hits.into_iter().map(|hit| hit.id).collect::<Vec<_>>(),).to_variant()
            }),
            (_, "GetSubsearchResultSet") => self.find(terms(1), invocation, |hits| {
                (hits.into_iter().map(|hit| hit.id).collect::<Vec<_>>(),).to_variant()
            }),
            (_, "GetResultMetas") => {
                let ids = parameters.child_value(0).get::<Vec<String>>().unwrap_or_default();
                let seen = self.seen.borrow();
                let metas: Vec<HashMap<String, glib::Variant>> = ids
                    .iter()
                    .filter_map(|id| seen.get(id))
                    .map(|hit| {
                        HashMap::from([
                            ("id".to_owned(), hit.id.to_variant()),
                            ("name".to_owned(), hit.title.to_variant()),
                            ("description".to_owned(), hit.byline.to_variant()),
                            ("gicon".to_owned(), self.icon.to_variant()),
                        ])
                    })
                    .collect();
                invocation.return_value(Some(&(metas,).to_variant()));
            }
            (_, "ActivateResult") => {
                let id = parameters.child_value(0).get::<String>().unwrap_or_default();
                let query = self.seen.borrow().get(&id).map(|hit| hit.query.clone());
                invocation.return_value(None);
                open(query.unwrap_or(id));
            }
            (_, "LaunchSearch") => {
                invocation.return_value(None);
                open(terms(0));
            }
            _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method),
        }
    }

    fn find(
        self: &Rc<Self>,
        query: String,
        invocation: gio::DBusMethodInvocation,
        reply: impl FnOnce(Vec<Hit>) -> glib::Variant + 'static,
    ) {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if query.chars().count() < SHORTEST {
            invocation.return_value(Some(&reply(Vec::new())));
            return;
        }
        let search = Rc::clone(self);
        // Ibis started only for this search stays up until it answers.
        let busy = self.app.upgrade().map(|app| app.hold());
        glib::spawn_future_local(async move {
            let hits = run(&query).await;
            drop(busy);
            search
                .seen
                .borrow_mut()
                .extend(hits.iter().map(|hit| (hit.id.clone(), hit.clone())));
            invocation.return_value(Some(&reply(hits)));
        });
    }
}

/// The command line's search over the app's libraries. Any failure (no
/// library chosen yet, a library that cannot be read) simply finds nothing:
/// system search is no place for Ibis's explanations; the picker gives them.
async fn run(query: &str) -> Vec<Hit> {
    let Ok(binary) = std::env::current_exe().map(|path| path.with_file_name("ibis")) else {
        return Vec::new();
    };
    let limit = LIMIT.to_string();
    let arguments = [
        binary.as_os_str(),
        "search".as_ref(),
        "--app-libraries".as_ref(),
        "--json".as_ref(),
        "--limit".as_ref(),
        limit.as_ref(),
        "--".as_ref(),
        query.as_ref(),
    ];
    let Ok(process) = gio::Subprocess::newv(
        &arguments,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    ) else {
        return Vec::new();
    };
    match process.communicate_utf8_future(None).await {
        Ok((Some(output), _)) => hits(&output),
        _ => Vec::new(),
    }
}

/// Read the hits of `ibis search --json`.
pub fn hits(output: &str) -> Vec<Hit> {
    let Ok(envelope) = serde_json::from_str::<Value>(output) else {
        return Vec::new();
    };
    let found = envelope.pointer("/data/hits").and_then(Value::as_array);
    found
        .into_iter()
        .flatten()
        .filter_map(|hit| {
            let data = hit.pointer("/item/object/data")?;
            let csl = data.get("csl")?;
            let field_text = |field: &str| {
                csl.get(field)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
            };
            let id = data.get("id")?;
            let id = format!("{}\u{1f}{}", id.get("library")?.as_str()?, id.get("key")?.as_str()?);
            let key = field_text("citation-key").map(str::to_owned).or_else(|| {
                data.pointer("/citation_keys/0/value")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
            let title = field_text("title").map_or_else(|| super::word("picker-native-untitled"), str::to_owned);
            let year = csl.pointer("/issued/date-parts/0/0").and_then(|year| {
                year.as_i64()
                    .map(|year| year.to_string())
                    .or_else(|| year.as_str().map(str::to_owned))
            });
            let names: Vec<&str> = csl
                .get("author")
                .or_else(|| csl.get("editor"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|author| {
                    author
                        .get("family")
                        .or_else(|| author.get("literal"))
                        .and_then(Value::as_str)
                })
                .collect();
            let authors = match names.as_slice() {
                [] => None,
                [one] => Some((*one).to_owned()),
                [one, two] => Some(format!("{one}, {two}")),
                [first, ..] => Some(super::word_with("picker-native-author-others", &[("author", first)])),
            };
            let byline = [authors, year, field_text("container-title").map(str::to_owned)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            Some(Hit {
                id,
                query: key.unwrap_or_else(|| title.clone()),
                title,
                byline,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_command_line_hits() {
        let output = r#"{"ibis":1,"ok":true,"data":{"hits":[{"item":{"object":{"kind":"record","data":{
            "id":{"library":"lib_1","key":"record:vale2024"},
            "citation_keys":[{"source":"bibtex","value":"vale2024"}],
            "csl":{"title":"Lantern gardens","author":[{"family":"Vale","given":"Ada"},{"family":"Okafor"},{"family":"Lund"}],
                   "issued":{"date-parts":[[2024,3]]},"container-title":"Imaginary Cities"}}}}},
            {"item":{"object":{"kind":"record","data":{"id":{"library":"lib_1","key":"record:x"},"csl":{}}}}}]}}"#;
        let found = hits(output);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].title, "Lantern gardens");
        assert_eq!(found[0].query, "vale2024");
        assert!(found[0].byline.starts_with("Vale"), "{}", found[0].byline);
        assert!(
            found[0].byline.ends_with("2024 · Imaginary Cities"),
            "{}",
            found[0].byline
        );
        assert_eq!(found[1].query, found[1].title);
        assert_ne!(found[0].id, found[1].id);
        assert!(hits("not json").is_empty());
    }
}
