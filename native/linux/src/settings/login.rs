use super::*;
use crate::{Compositor, application_id, portal, shortcut::Parent};

pub fn row(
    declared: &Row,
    words: &BTreeMap<&'static str, String>,
    window: &adw::Window,
    // Whether Ibis starts at login, and whether the desktop just refused to change it.
    report: Rc<dyn Fn(bool, bool)>,
) -> adw::ActionRow {
    let row = action_row(declared, words);
    let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
    row.add_suffix(&switch);
    row.set_activatable_widget(Some(&switch));
    let state = Rc::new(Cell::new(false));
    let pending = Rc::new(Cell::new(false));
    let help = words[declared.help_line].clone();
    window.connect_map(glib::clone!(
        #[strong]
        report,
        #[weak]
        switch,
        #[strong]
        state,
        #[strong]
        pending,
        move |_| {
            if pending.get() {
                return;
            }
            // The Background portal has no autostart getter. Its host-app entry
            // is the desktop's record and also reflects edits outside Ibis.
            let entry = entry();
            let key = glib::KeyFile::new();
            let on = key.load_from_file(entry, glib::KeyFileFlags::NONE).is_ok()
                && !key.boolean("Desktop Entry", "Hidden").unwrap_or(false)
                && key
                    .boolean("Desktop Entry", "X-GNOME-Autostart-enabled")
                    .unwrap_or(true);
            state.set(on);
            switch.set_active(on);
            switch.set_state(on);
            report(on, false);
        }
    ));
    switch.connect_state_set(glib::clone!(
        #[weak]
        window,
        #[weak]
        row,
        #[strong]
        state,
        #[strong]
        pending,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |switch, enabled| {
            if pending.get() || enabled == state.get() {
                return glib::Propagation::Proceed;
            }
            pending.set(true);
            switch.set_sensitive(false);
            let (switch, row, state, pending, help) = (
                switch.clone(),
                row.clone(),
                state.clone(),
                pending.clone(),
                help.clone(),
            );
            let surface = window.surface();
            let report = report.clone();
            glib::spawn_future_local(async move {
                let answer = request(surface, enabled, &help).await;
                let message = match answer {
                    Ok(actual) if actual == enabled => None,
                    Ok(_) | Err(portal::Failure::Refused) => Some("general-login-refused"),
                    Err(portal::Failure::Unavailable) => Some("general-login-unsupported"),
                };
                if let Ok(actual) = answer {
                    state.set(actual);
                }
                let subtitle =
                    message.and_then(|id| catalogue::text(id, None, &[("platform", "linux"), ("name", "Ibis")]));
                row.set_subtitle(subtitle.as_deref().unwrap_or(&help));
                switch.set_active(state.get());
                switch.set_state(state.get());
                pending.set(false);
                switch.set_sensitive(true);
                report(state.get(), message.is_some());
            });
            glib::Propagation::Stop
        }
    ));
    row
}

pub(super) async fn request(surface: Option<gdk::Surface>, enabled: bool, help: &str) -> Result<bool, portal::Failure> {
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
