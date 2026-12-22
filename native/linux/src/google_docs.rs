//! Draw pairing notices from the bundled Google Docs listener.
use adw::prelude::*;
use gtk::{gio, glib};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

pub fn start() {
    if !std::env::var("IBIS_GOOGLE_DOCS_ORIGIN").is_ok_and(|origin| ibis_engine::google_docs::deployment(&origin)) {
        return;
    }
    let Ok(binary) = std::env::current_exe() else { return };
    let Ok(mut child) = Command::new(binary.with_file_name("ibis"))
        .args(["gdocs", "serve", "--language", ibis_engine::catalogue::language().tag()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
    else {
        return;
    };
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return;
    };
    glib::spawn_future_local(async move {
        let mut lines = BufReader::new(output).lines();
        while let Ok((next, Some(Ok(line)))) = gio::spawn_blocking(move || {
            let line = lines.next();
            (lines, line)
        })
        .await
        {
            lines = next;
            let Ok(notice) = serde_json::from_str::<ibis_engine::google_docs::PairingNotice>(&line) else {
                break;
            };
            let dialog = adw::AlertDialog::new(Some(&notice.title), Some(&notice.origin));
            dialog.add_responses(&[("cancel", &notice.cancel), ("allow", &notice.allow)]);
            dialog.set_close_response("cancel");
            dialog.set_default_response(Some("cancel"));
            let parent = gio::Application::default()
                .and_downcast::<gtk::Application>()
                .and_then(|app| app.active_window())
                .filter(|window| window.is_visible());
            let allow = dialog.choose_future(parent.as_ref()).await == "allow";
            let reply = serde_json::json!({ "id": notice.id, "allow": allow });
            if writeln!(input, "{reply}").is_err() {
                break;
            }
        }
        drop(input);
        let _ = gio::spawn_blocking(move || child.wait()).await;
    });
}
