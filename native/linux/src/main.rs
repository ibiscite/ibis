mod about;
mod application;
mod compositor;
mod delivery;
mod demo;
mod demo_window;
mod desktop_focus;
mod drops;
mod engine;
mod forms;
mod give_back;
mod google_docs;
mod hyprland;
mod ibis_window;
mod icons;
mod keys;
mod kwin;
mod layout_tokens;
mod picker;
mod portal;
mod preview_client;
mod preview_page;
mod preview_window;
mod redraw;
mod review;
mod saves;
mod screen_text;
mod settings;
mod setup_question;
mod shortcut;
mod system_search;
mod taken;
mod tray;

use adw::prelude::*;
use compositor::Compositor;
use gtk::{gdk, gio, glib};
use ibis_core::contract::Direction;
use ibis_engine::catalogue;
use layout_tokens::design;
use picker::{PickerApplication, is_picker_scheme};
use std::process::ExitCode;
use std::rc::Rc;

/// A system dialog the person closed is no failure.
fn dismissed(error: &glib::Error) -> bool {
    error.matches(gtk::DialogError::Dismissed) || error.matches(gio::IOErrorEnum::Cancelled)
}

/// A desktop notification; the next one with the same `id` replaces it.
fn notify(id: &str, text: &str) {
    if let Some(app) = gio::Application::default() {
        let notice = gio::Notification::new(&word("picker-native-app"));
        notice.set_body(Some(text));
        app.send_notification(Some(id), &notice);
    }
}

fn local_path(file: gio::File) -> Option<String> {
    file.path()?.into_os_string().into_string().ok()
}

fn word(id: &str) -> String {
    catalogue::text(id, None, &[]).unwrap_or_default()
}

fn word_with(id: &str, args: &[(&str, &str)]) -> String {
    catalogue::text(id, None, args).unwrap_or_default()
}

/// The application ID of the copy the .run installs.
const INSTALLED_ID: &str = "org.ibiscite.Ibis";

fn application_id() -> &'static str {
    if ibis_engine::updates::Installation::running().is_some() {
        INSTALLED_ID
    } else {
        env!("IBIS_GTK_APPLICATION_ID")
    }
}

/// The command that opens Ibis, as its desktop entry starts it, such as
/// `ibis-gtk` or `ibis-nightly`.
fn launcher() -> String {
    if let Some(installed) = ibis_engine::updates::Installation::running() {
        return installed.picker().display().to_string();
    }
    let desktop = format!("{}.desktop", application_id());
    gio::AppInfo::all()
        .into_iter()
        .find(|app| app.id().is_some_and(|id| id == desktop))
        .and_then(|app| app.executable())
        .filter(|program| !program.as_os_str().is_empty())
        .or_else(|| std::env::args_os().next().map(std::path::PathBuf::from))
        .and_then(|program| program.file_name().map(|name| name.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "ibis-gtk".to_owned())
}

/// Says why this build does not open, until the person closes it.
fn show_refusal(refusal: &str) {
    let ended = glib::MainLoop::new(None, false);
    let close = ended.clone();
    let dialog = gtk::AlertDialog::builder().message(refusal).build();
    dialog.choose(None::<&gtk::Window>, gio::Cancellable::NONE, move |_| close.quit());
    ended.run();
}

/// The person's languages, best first, as gettext reads them: `LANGUAGE`'s
/// list, unless the locale is C, then the locale of `LC_ALL`, `LC_MESSAGES` or
/// `LANG`. Not GLib's expanded list, whose bare `zh` after `zh_TW` would pick
/// Simplified Chinese for someone who reads Traditional.
fn preferred_languages(variable: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let set = |name: &str| variable(name).filter(|value| !value.is_empty());
    let locale = set("LC_ALL").or_else(|| set("LC_MESSAGES")).or_else(|| set("LANG"));
    let plain = locale
        .as_deref()
        .is_none_or(|locale| matches!(locale.split(['.', '@']).next(), Some("C" | "POSIX")));
    // As gettext: a nonempty LANGUAGE list replaces the locale, unless the
    // locale is C, where only the source language (English) is used.
    let listed = set("LANGUAGE")
        .filter(|_| !plain)
        .map(|list| {
            list.split(':')
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty());
    listed.unwrap_or_else(|| locale.into_iter().collect())
}

#[derive(Default)]
struct PreviewOptions {
    library: Option<String>,
    page: Option<String>,
    find: Option<String>,
}

fn preview_options(args: &[std::ffi::OsString]) -> Option<PreviewOptions> {
    let mut options = PreviewOptions::default();
    let (switches, remainder) = args.as_chunks::<2>();
    for [flag, value] in switches {
        let field = match flag.to_str()? {
            "--file" => &mut options.library,
            "--page" => &mut options.page,
            "--find" => &mut options.find,
            _ => return None,
        };
        if field.replace(value.to_str()?.to_owned()).is_some() {
            return None;
        }
    }
    remainder.is_empty().then_some(options)
}

enum Open {
    Document(String),
    Library(String),
}

fn open_file(file: &gio::File) -> Option<Open> {
    let path = file.path()?;
    let name = engine::absolute_filename(path.as_os_str()).ok()?;
    if ibis_engine::home::names_a_document(&path) {
        Some(Open::Document(name))
    } else if ibis_engine::names_a_library(&path) || path.is_dir() {
        Some(Open::Library(name))
    } else {
        None
    }
}

/// The app, ready to open a picker once it runs.
fn application(flags: gio::ApplicationFlags) -> (application::Application, Rc<PickerApplication>) {
    let app = application::Application::new(application_id(), flags);
    let picker = Rc::new(PickerApplication::default());
    app.connect_shutdown(|_| engine::shutdown());
    app.connect_startup(glib::clone!(
        #[strong]
        picker,
        move |app| {
            // GTK took its direction from the system's locale when it started;
            // lay out in the interface language's.
            gtk::Widget::set_default_direction(match catalogue::direction() {
                Direction::LeftToRight => gtk::TextDirection::Ltr,
                Direction::RightToLeft => gtk::TextDirection::Rtl,
            });
            // A message that can be copied is not highlighted when it takes the focus.
            if let Some(settings) = gtk::Settings::default() {
                settings.set_gtk_label_select_on_focus(false);
            }
            picker.start(app.upcast_ref())
        }
    ));
    (app, picker)
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.len() == 1 && arguments[0] == "--application-id" {
        println!("{}", application_id());
        return ExitCode::SUCCESS;
    }
    if arguments.len() == 1 && arguments[0] == "--version" {
        println!("{}", ibis_core::VERSION);
        return ExitCode::SUCCESS;
    }
    let preferred = preferred_languages(|name| std::env::var(name).ok());
    catalogue::use_language(ibis_native::language::for_shell(preferred.iter().map(String::as_str)));
    // D-Bus starts Ibis as a service for GNOME's search (system_search.rs):
    // GApplication runs it without a window until something asks for one.
    let service = arguments.len() == 1 && arguments[0] == "--gapplication-service";
    if let Some(refusal) = ibis_os::paths::refusal() {
        if !service && gtk::init().is_ok() {
            show_refusal(refusal);
        }
        return ExitCode::FAILURE;
    }
    if let [flag, shortcut] = arguments.as_slice()
        && flag == demo_window::FLAG
    {
        return demo_window::run(shortcut.to_str().unwrap_or_default());
    }
    if arguments.len() == 1 && arguments[0] == ibis_engine::updates::SETUP_QUESTION {
        return setup_question::run();
    }
    if arguments.len() == 1 && arguments[0] == ibis_engine::updates::SETUP_FAILED {
        return setup_question::failed();
    }
    let walker = arguments.len() == 1 && arguments[0] == "--walker";
    let writer = matches!(arguments.as_slice(), [flag, token] if flag == "--writer" && token.len() == 32);
    let preview = arguments.first().is_some_and(|argument| argument == "--preview");
    let evidence = matches!(arguments.as_slice(), [flag, _] if flag == "--evidence");
    let file = match arguments.as_slice() {
        [] => None,
        _ if service || preview || evidence || walker || writer => None,
        [url] if url.to_str().is_some_and(is_picker_scheme) => url.to_str().map(str::to_owned),
        [url] if url.as_encoded_bytes().starts_with(b"file:") => {
            let Some(path) = gio::File::for_uri(&url.to_string_lossy()).path() else {
                return ExitCode::FAILURE;
            };
            let Ok(path) = engine::absolute_filename(path.as_os_str()) else {
                return ExitCode::FAILURE;
            };
            Some(path)
        }
        [path] if !path.as_encoded_bytes().starts_with(b"-") => match engine::absolute_filename(path) {
            Ok(path) => Some(path),
            Err(_) => {
                eprintln!("The library path must be valid UTF-8.");
                return ExitCode::FAILURE;
            }
        },
        _ => {
            eprintln!("Usage: ibis-gtk [BIBTEX_FILE]");
            return ExitCode::FAILURE;
        }
    };
    let mut flags = gio::ApplicationFlags::HANDLES_OPEN | gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    // A test build of the Nightly has its application ID: it never hands a file
    // to the person's own running Ibis, nor takes theirs. Checks have a bus of their own.
    if !ibis_os::own::may_touch()
        && !ibis_os::paths::test_profile()
        && application_id() != "org.ibiscite.Ibis.Development"
    {
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let (app, picker) = application(flags);
    app.connect_activate(glib::clone!(
        #[strong]
        picker,
        move |app| picker.launch(app.upcast_ref(), None)
    ));
    app.connect_open(glib::clone!(
        #[strong]
        picker,
        move |app, files, _| {
            if let [file] = files {
                if let Some(query) = ibis_engine::picker_link(&file.uri()) {
                    picker.open_query(app.upcast_ref(), &query);
                    return;
                }
                match open_file(file) {
                    Some(Open::Library(path)) => picker.launch(app.upcast_ref(), Some(path)),
                    Some(Open::Document(path)) => app.activate_action("open-document", Some(&path.to_variant())),
                    None => show_refusal(&word("home-unsupported-document")),
                }
            }
        }
    ));
    app.connect_command_line(glib::clone!(
        #[strong]
        picker,
        move |app, command| {
            let arguments = command.arguments();
            let args = arguments.get(1..).unwrap_or_default();
            let args = if args.first().is_some_and(|argument| argument == "--") {
                &args[1..]
            } else {
                args
            };
            if let [flag, token] = args
                && flag == "--writer"
            {
                let Some(token) = token.to_str() else {
                    return glib::ExitCode::FAILURE;
                };
                picker.open_writer(app.upcast_ref(), token.to_owned());
            } else if let [flag, ticket] = args
                && flag == "--evidence"
            {
                let Some(offer) = ticket.to_str().map(str::to_owned) else {
                    return glib::ExitCode::FAILURE;
                };
                let target = ibis_engine::preview::contract::PreviewTargetRequest::Quote { offer };
                picker.open_preview_target(app.upcast_ref(), target, None, None, None);
            } else if args.len() == 1 && args[0] == "--walker" {
                system_search::walker(app.upcast_ref());
            } else if args.first().is_some_and(|argument| argument == "--preview") {
                let Some(target) = args.get(1).and_then(|target| target.to_str()) else {
                    return glib::ExitCode::FAILURE;
                };
                let Some(PreviewOptions { library, page, find }) = preview_options(&args[2..]) else {
                    return glib::ExitCode::FAILURE;
                };
                let path = std::path::Path::new(target);
                let path = command
                    .cwd()
                    .map(|cwd| cwd.join(path))
                    .unwrap_or_else(|| path.to_path_buf());
                let target = if path.is_file()
                    || target.starts_with(['.', '/'])
                    || target.to_ascii_lowercase().ends_with(".pdf")
                {
                    ibis_engine::preview::contract::PreviewTargetRequest::File {
                        path: path.to_string_lossy().into_owned(),
                    }
                } else {
                    ibis_engine::preview::contract::PreviewTargetRequest::Key {
                        key: target.to_string(),
                    }
                };
                picker.open_preview_target(app.upcast_ref(), target, library, page, find);
            } else if let [file] = args {
                if let Some(url) = file.to_str().filter(|s| is_picker_scheme(s)) {
                    let Some(query) = ibis_engine::picker_link(url) else {
                        return glib::ExitCode::FAILURE;
                    };
                    picker.open_query(app.upcast_ref(), &query);
                } else {
                    app.open(&[gio::File::for_path(file)], "");
                }
            } else {
                app.activate();
            }
            glib::ExitCode::SUCCESS
        }
    ));
    // A service stays a while after its last search, so the overview's
    // follow-up calls find it running. A normal launch quits as before.
    if service {
        app.set_inactivity_timeout(30_000);
    }
    let mut arguments = vec!["ibis-gtk".to_string()];
    if preview || evidence || walker || writer {
        // Stop GApplication's local option parser so the primary instance gets
        // the launcher arguments, including options used only by the reader.
        arguments.push("--".into());
        let utf8: Result<Vec<_>, _> = std::env::args_os()
            .skip(1)
            .map(std::ffi::OsString::into_string)
            .collect();
        let Ok(utf8) = utf8 else {
            eprintln!("The preview arguments must be valid UTF-8.");
            return ExitCode::FAILURE;
        };
        arguments.extend(utf8);
    } else {
        arguments.extend(file);
    }
    if service {
        arguments.push("--gapplication-service".into());
    }
    app.run_with_args(&arguments).into()
}

/// On popup GTK relates each item to a presentation-only label. AT-SPI
/// cannot read that target, and the relation takes precedence over Label.
fn name_menu_items(widget: &gtk::Widget) {
    let mut children = std::iter::successors(widget.first_child(), |child| child.next_sibling());
    if widget.accessible_role() == gtk::AccessibleRole::MenuItem {
        if let Some(label) = children.find_map(|child| child.downcast::<gtk::Label>().ok()) {
            widget.reset_relation(gtk::AccessibleRelation::LabelledBy);
            widget.update_property(&[gtk::accessible::Property::Label(&label.text())]);
        }
    } else {
        for child in children {
            name_menu_items(&child);
        }
    }
}

/// The citation for the clipboard: plain text, and the rich text the engine
/// granted for a formatted style, so a word processor keeps its italics.
fn citation_content(text: &str, html: Option<&str>, rtf: Option<&str>) -> gdk::ContentProvider {
    let mut kinds = vec![gdk::ContentProvider::for_value(&text.to_value())];
    if let Some(html) = html {
        kinds.push(gdk::ContentProvider::for_bytes(
            "text/html",
            &glib::Bytes::from(html.as_bytes()),
        ));
    }
    if let Some(rtf) = rtf {
        let bytes = glib::Bytes::from(rtf.as_bytes());
        kinds.push(gdk::ContentProvider::for_bytes("text/rtf", &bytes));
        kinds.push(gdk::ContentProvider::for_bytes("application/rtf", &bytes));
    }
    gdk::ContentProvider::new_union(&kinds)
}

/// Opens a link, or a local PDF at `page` when the desktop's PDF app takes a
/// page on its command line (Papers, Evince and their forks, Okular); any
/// other app opens the file at its start.
fn open_link(uri: &str, page: Option<std::num::NonZeroU32>) -> bool {
    use gio::prelude::*;
    let launch = || gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>).is_ok();
    let Some(page) = page.filter(|_| uri.starts_with("file:")) else {
        return launch();
    };
    let Some(app) = gio::AppInfo::default_for_type("application/pdf", false) else {
        return launch();
    };
    let Some(program) = app.executable() else {
        return launch();
    };
    let flag = match program.file_name().and_then(|name| name.to_str()) {
        Some("papers" | "evince" | "atril" | "xreader") => format!("--page-index={page}"),
        Some("okular") => format!("--page={page}"),
        _ => return launch(),
    };
    let command = format!("{} {flag}", glib::shell_quote(&program).to_string_lossy());
    gio::AppInfo::create_from_commandline(command, None, gio::AppInfoCreateFlags::NONE)
        .and_then(|opener| opener.launch_uris(&[uri], None::<&gio::AppLaunchContext>))
        .map_or_else(|_| launch(), |()| true)
}

#[cfg(test)]
mod language_tests {
    use super::preferred_languages;

    #[test]
    fn languages_are_read_as_gettext_reads_them() {
        let listed = |pairs: &[(&str, &str)]| {
            preferred_languages(|name| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(listed(&[("LANG", "zh_CN.UTF-8")]), ["zh_CN.UTF-8"]);
        assert_eq!(listed(&[("LANGUAGE", "fr:ar"), ("LANG", "fr_FR.UTF-8")]), ["fr", "ar"]);
        assert_ne!(listed(&[("LANGUAGE", "ar"), ("LANG", "C.UTF-8")]), ["ar"]);
        assert_eq!(listed(&[("LANGUAGE", ":"), ("LANG", "zh_CN.UTF-8")]), ["zh_CN.UTF-8"]);
        assert_eq!(
            listed(&[("LC_ALL", "zh_CN.UTF-8"), ("LANG", "en_US.UTF-8")]),
            ["zh_CN.UTF-8"]
        );
    }
}

#[test]
fn open_with_routes_local_manuscripts_but_keeps_libraries_in_the_picker() {
    let manuscript = gio::File::for_uri("file:///invented/Tidal%20Notebook.QMD");
    assert!(matches!(open_file(&manuscript), Some(Open::Document(path)) if path == "/invented/Tidal Notebook.QMD"));
    for name in ["draft.DOCX", "paper.odt", "paper.tex", "paper.markdown", "paper.typ"] {
        assert!(matches!(open_file(&gio::File::for_path(name)), Some(Open::Document(_))));
    }
    for name in ["lanterns.BIB", "lanterns.csljson", "lanterns.ris"] {
        assert!(matches!(open_file(&gio::File::for_path(name)), Some(Open::Library(_))));
    }
    assert!(open_file(&gio::File::for_path("/invented/music.wav")).is_none());
    assert!(open_file(&gio::File::for_uri("https://example.invalid/draft.docx")).is_none());
}
