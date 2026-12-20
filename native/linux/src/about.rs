use adw::prelude::*;
use ibis_core::contract::diagnostics::FeedbackKind;
use ibis_engine::about;

const COPY_VERSION: &str = "ibis:copy-version";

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
