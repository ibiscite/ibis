use crate::layout_tokens::design;
use adw::prelude::*;
use gtk::glib;
use ibis_core::contract::diagnostics::FeedbackKind;
use ibis_core::contract::settings::SettingsLicencesRequest;
use ibis_engine::about;

const COPY_VERSION: &str = "ibis:copy-version";

/// The version, build commit and channel, as Copy Version gives them.
pub fn version_line() -> String {
    let version = ibis_core::VERSION;
    match about::BUILD_COMMIT {
        Some(commit) => format!("{} ({commit})", version.strip_suffix(&format!("+{commit}")).unwrap_or(version)),
        None => version.to_owned(),
    }
}

/// Ibis's own licence, read in a native dialog.
pub fn licence(parent: &impl IsA<gtk::Widget>) {
    let text = about::licences(SettingsLicencesRequest::Project {})
        .ok()
        .and_then(|result| result.text)
        .unwrap_or_default();
    let view = adw::NavigationView::new();
    view.add(&text_page(&crate::word("settings-about-licence"), &text));
    dialog(&crate::word("settings-about-licence"), &view).present(Some(parent));
}

/// Every bundled component and its licence: a searchable list, each opening its text.
pub fn open_source(parent: &impl IsA<gtk::Widget>) {
    let title = crate::word("settings-about-open-source");
    let components = about::licences(SettingsLicencesRequest::List {})
        .map(|result| result.components)
        .unwrap_or_default();
    let view = adw::NavigationView::new();
    let search = gtk::SearchEntry::builder()
        .placeholder_text(crate::word("settings-licences-search"))
        .hexpand(true)
        .build();
    search.update_property(&[gtk::accessible::Property::Label(&title)]);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .valign(gtk::Align::Start)
        .build();
    for component in components {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&component.name))
            .subtitle(glib::markup_escape_text(&format!("{} · {}", component.version, component.expression)))
            .activatable(true)
            .build();
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let id = component.id.clone();
        let name = component.name.clone();
        row.connect_activated(glib::clone!(
            #[weak]
            view,
            move |_| {
                let text = about::licences(SettingsLicencesRequest::View { component: id.clone() })
                    .ok()
                    .and_then(|result| result.text)
                    .unwrap_or_default();
                view.push(&text_page(&name, &text));
            }
        ));
        list.append(&row);
    }
    list.set_filter_func(glib::clone!(
        #[weak]
        search,
        #[upgrade_or]
        true,
        move |row| {
            let wanted = search.text().to_lowercase();
            row.downcast_ref::<adw::ActionRow>().is_none_or(|row| {
                wanted.is_empty()
                    || row.title().to_lowercase().contains(&wanted)
                    || row.subtitle().is_some_and(|line| line.to_lowercase().contains(&wanted))
            })
        }
    ));
    search.connect_search_changed(glib::clone!(
        #[weak]
        list,
        move |_| list.invalidate_filter()
    ));
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .margin_top(design::GAP_GROUP)
        .margin_bottom(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    content.append(&search);
    content.append(&list);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&content)
            .build(),
    ));
    view.add(&adw::NavigationPage::builder().title(&title).child(&toolbar).build());
    let shown = dialog(&title, &view);
    search.set_key_capture_widget(Some(&shown));
    shown.present(Some(parent));
}

fn dialog(title: &str, view: &adw::NavigationView) -> adw::Dialog {
    adw::Dialog::builder()
        .title(title)
        .content_width(560)
        .content_height(480)
        .child(view)
        .build()
}

fn text_page(title: &str, text: &str) -> adw::NavigationPage {
    let label = gtk::Label::builder()
        .label(text)
        .wrap(true)
        .selectable(true)
        .xalign(0.0)
        .yalign(0.0)
        .css_classes(["monospace"])
        .margin_top(design::GAP_GROUP)
        .margin_bottom(design::GAP_GROUP)
        .margin_start(design::GAP_GROUP)
        .margin_end(design::GAP_GROUP)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&label)
            .build(),
    ));
    adw::NavigationPage::builder().title(title).child(&toolbar).build()
}

/// The prefilled new-issue page for a problem or an idea.
pub fn feedback(kind: FeedbackKind) -> String {
    about::feedback(kind, None).url
}

pub fn show(app: &adw::Application, version: &str, commit: Option<&str>) -> adw::AboutDialog {
    let dialog = adw::AboutDialog::builder()
        .application_name(crate::word("picker-native-app"))
        .application_icon(crate::application_id())
        .version(version)
        .comments(crate::word("about-mission"))
        .license_type(match about::LICENCE {
            "AGPL-3.0-or-later" => gtk::License::Agpl30,
            _ => gtk::License::Custom,
        })
        .issue_url(feedback(FeedbackKind::Problem))
        .build();
    dialog.set_website(about::WEBSITE);
    dialog.add_link(&crate::word("about-idea"), &feedback(FeedbackKind::Idea));
    dialog.add_link(&crate::word("about-source"), about::SOURCE);
    dialog.add_link(&crate::word("app-tray-whats-new"), about::RELEASES);
    dialog.add_link(&crate::word("settings-about-changelog"), about::CHANGELOG);
    dialog.add_link(&crate::word("settings-about-privacy"), about::PRIVACY);
    dialog.add_link(&crate::word("settings-about-trademarks"), about::TRADEMARKS);
    dialog.add_link(&crate::word("about-copy-version"), COPY_VERSION);
    let line = commit.map_or_else(
        || version.to_owned(),
        |commit| {
            let version = version.strip_suffix(&format!("+{commit}")).unwrap_or(version);
            format!("{version} ({commit})")
        },
    );
    dialog.connect_activate_link(move |dialog, uri| {
        if uri != COPY_VERSION {
            return false;
        }
        dialog.clipboard().set_text(&line);
        true
    });
    dialog.present(gtk::Widget::NONE);
    if let Some(window) = dialog.root().and_downcast::<gtk::Window>() {
        window.set_application(Some(app));
    }
    dialog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn about_copies_the_full_version_and_uses_engine_metadata() {
        adw::init().unwrap();
        let app = adw::Application::builder()
            .application_id("org.ibiscite.Test.About")
            .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gtk::gio::Cancellable::NONE).unwrap();
        let picker = adw::ApplicationWindow::builder().application(&app).build();
        picker.present();
        let dialog = show(&app, "0.0.0-invented+abc1234", Some("abc1234"));
        let window = dialog.root().and_downcast::<gtk::Window>().unwrap();
        assert_eq!(window.application().as_ref(), Some(app.upcast_ref()));
        assert_ne!(&window, picker.upcast_ref::<gtk::Window>());
        assert!(dialog.issue_url().contains("/issues/new?template=bug_report.yml"));
        assert_eq!(dialog.license_type(), gtk::License::Agpl30);
        assert!(dialog.emit_by_name::<bool>("activate-link", &[&COPY_VERSION]));
        let clipboard = window.clipboard();
        let text = gtk::glib::MainContext::default()
            .block_on(clipboard.read_text_future())
            .unwrap();
        assert_eq!(text.as_deref(), Some("0.0.0-invented (abc1234)"));
        window.close();
        picker.close();
    }
}
