use super::*;
use crate::{Compositor, application_id, portal, shortcut::Parent};

pub fn row(declared: &Row, words: &BTreeMap<&'static str, String>, window: &adw::Window) -> adw::ActionRow {
    let row = action_row(declared, words);
    let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
    row.add_suffix(&switch);
    row.set_activatable_widget(Some(&switch));
    // The Background portal has no getter. Re-read the desktop's record on
    // every open, except while a request is outstanding.
    let weak = switch.downgrade();
    window.connect_map(move |_| {
        if let Some(switch) = weak.upgrade()
            && switch.is_sensitive()
        {
            let on = enabled(&entry()).unwrap_or(false);
            switch.set_sensitive(false);
            switch.set_active(on);
            switch.set_state(on);
            switch.set_sensitive(true);
        }
    });
    let help = words[declared.help_line].clone();
    let weak = row.downgrade();
    switch.connect_state_set(move |switch, enabled| {
        let Some(row) = weak.upgrade() else {
            return glib::Propagation::Stop;
        };
        if !switch.is_sensitive() || switch.state() == enabled {
            return glib::Propagation::Proceed;
        }
        switch.set_sensitive(false);
        let previous = switch.state();
        let surface = switch.native().and_then(|native| native.surface());
        let (switch, help) = (switch.clone(), help.clone());
        glib::spawn_future_local(async move {
            let answer = request(surface, enabled, &help).await;
            let message = match answer {
                Ok(on) if on == enabled => None,
                Ok(_) | Err(portal::Failure::Refused) => Some("general-login-refused"),
                Err(portal::Failure::Unavailable) => Some("general-login-unsupported"),
            };
            let subtitle = message.and_then(|id| catalogue::text(id, None, &[("platform", "linux"), ("name", "Ibis")]));
            row.set_subtitle(subtitle.as_deref().unwrap_or(&help));
            let on = answer.unwrap_or(previous);
            switch.set_active(on);
            switch.set_state(on);
            switch.set_sensitive(true);
        });
        glib::Propagation::Stop
    });
    row
}

pub(crate) async fn request(surface: Option<gdk::Surface>, enabled: bool, help: &str) -> Result<bool, portal::Failure> {
    // The portal and the autostart folder know Ibis by its application ID alone.
    if !ibis_os::own::may_touch() {
        return Err(portal::Failure::Unavailable);
    }
    if Compositor::current() != Compositor::Hyprland {
        let parent = match surface {
            Some(surface) => Parent::export(surface).await,
            None => None,
        };
        let parent_id = parent.as_ref().map_or_else(String::new, Parent::identifier);
        match portal::request_login(&parent_id, enabled, help).await {
            Err(portal::Failure::Unavailable) => {}
            answer => return answer,
        }
    }
    // Only where there is no Background portal. Never override a refusal.
    own_entry(enabled).ok_or(portal::Failure::Unavailable)
}

/// Ibis's own XDG autostart entry, where the Background portal also keeps it.
fn entry() -> std::path::PathBuf {
    glib::user_config_dir()
        .join("autostart")
        .join(format!("{}.desktop", application_id()))
}

/// Write or remove the autostart entry the portal would have; the answer is
/// whether Ibis now starts at login.
fn own_entry(enabled: bool) -> Option<bool> {
    let entry = entry();
    if !enabled {
        return match std::fs::remove_file(&entry) {
            Ok(()) => Some(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(false),
            Err(_) => None,
        };
    }
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Ibis\nExec=\"{}\"\nIcon={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        crate::launcher(),
        application_id()
    );
    std::fs::create_dir_all(entry.parent()?).ok()?;
    ibis_os::atomic_file::AtomicFile::new(&entry, text.as_bytes())
        .and_then(|file| file.replace())
        .ok()?;
    Some(true)
}

fn enabled(path: &std::path::Path) -> Option<bool> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
        Err(_) => None,
        Ok(text) => autostart(&text),
    }
}

fn autostart(text: &str) -> Option<bool> {
    let key = glib::KeyFile::new();
    key.load_from_data(text, glib::KeyFileFlags::NONE).ok()?;
    let flag = |name, fallback| {
        let group = "Desktop Entry";
        if key.has_key(group, name).ok()? {
            key.boolean(group, name).ok()
        } else {
            Some(fallback)
        }
    };
    Some(!flag("Hidden", false)? && flag("X-GNOME-Autostart-enabled", true)?)
}

pub(crate) fn can_enable() -> bool {
    ibis_os::own::may_touch() && enabled(&entry()) == Some(false)
}

#[test]
fn desktop_overrides_and_unreadable_entries_are_distinct() {
    let state = |flags: &str| autostart(&format!("[Desktop Entry]\nType=Application\n{flags}"));
    assert_eq!(state(""), Some(true));
    assert_eq!(state("Hidden=true"), Some(false));
    assert_eq!(state("X-GNOME-Autostart-enabled=false"), Some(false));
    assert_eq!(state("Hidden=broken"), None);
}
