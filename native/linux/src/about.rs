use adw::prelude::*;
use ibis_engine::{about, catalogue};

const COPY_VERSION: &str = "ibis:copy-version";

pub fn show(parent: &impl IsA<gtk::Widget>, version: &str) {
    build(version).present(Some(parent));
}

fn build(version: &str) -> adw::AboutDialog {
    let dialog = adw::AboutDialog::builder()
        .application_name(crate::word("picker-native-app"))
        .application_icon(crate::application_id())
        .version(version)
        .comments(crate::word("about-mission"))
        .license_type(match about::LICENCE {
            "AGPL-3.0-or-later" => gtk::License::Agpl30,
            _ => gtk::License::Custom,
        })
        .issue_url(about::PROBLEMS)
        .build();
    dialog.add_link(&crate::word("about-source"), about::SOURCE);
    dialog.add_link(&crate::word("app-tray-whats-new"), about::RELEASES);
    dialog.add_link(&crate::word("about-copy-version"), COPY_VERSION);
    let line = catalogue::text("about-version", None, &[("version", version)]).unwrap_or_else(|| version.to_owned());
    dialog.connect_activate_link(move |dialog, uri| {
        if uri != COPY_VERSION {
            return false;
        }
        dialog.clipboard().set_text(&line);
        true
    });
    dialog
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn about_copies_the_full_version_and_uses_engine_metadata() {
        adw::init().unwrap();
        let window = gtk::Window::new();
        window.present();
        let dialog = build("0.0.0-invented");
        dialog.present(Some(&window));
        assert_eq!(dialog.issue_url(), about::PROBLEMS);
        assert_eq!(dialog.license_type(), gtk::License::Agpl30);
        assert!(dialog.emit_by_name::<bool>("activate-link", &[&COPY_VERSION]));
        let clipboard = window.clipboard();
        let text = gtk::glib::MainContext::default()
            .block_on(clipboard.read_text_future())
            .unwrap();
        assert_eq!(text.as_deref(), Some("Version 0.0.0-invented"));
        window.close();
    }
}
