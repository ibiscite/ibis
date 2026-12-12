//! The Ibis add-on in LibreOffice: its state, and Add to LibreOffice while
//! it is due. The bundled `ibis libreoffice` does the work, so nobody needs a
//! terminal: setup hands the add-on to LibreOffice, which asks the person.

use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct Status {
    state: String,
}

/// What `ibis --json libreoffice ARGS` answered: the add-on's state, or the command's reason.
fn run(argument: &'static str) -> Result<String, String> {
    let binary = std::env::current_exe()
        .map(|path| path.with_file_name("ibis"))
        .map_err(|error| error.to_string())?;
    let output = std::process::Command::new(binary)
        .args(["--json", "libreoffice", argument])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        // The command words its reason in English (decision 0080), so it stays a detail under ours.
        let said = String::from_utf8_lossy(&output.stderr);
        return Err(said.lines().last().unwrap_or_default().trim_start_matches("ibis: ").to_owned());
    }
    serde_json::from_slice::<Status>(&output.stdout)
        .map(|status| status.state)
        .map_err(|error| error.to_string())
}

/// Settings' LibreOffice row. Its state is read when Settings shows and again
/// whenever the window comes back to the front, as after LibreOffice's prompt.
pub fn row(declared: &Row, words: &BTreeMap<&'static str, String>, window: &adw::Window) -> adw::ActionRow {
    let row = action_row(declared, words);
    let states: Vec<(String, String, Option<String>)> = match &declared.control {
        Control::Status { states } => states
            .iter()
            .map(|state| {
                let action = state.action.as_ref().map(|action| words[action.label].clone());
                (state.id.to_owned(), words[state.text].clone(), action)
            })
            .collect(),
        _ => Vec::new(),
    };
    let help = words[declared.help_line].clone();
    // The state's line is kept from the start, so the page does not move when it arrives.
    row.set_subtitle(&format!("{help}\n\u{2002}"));
    let button = gtk::Button::builder().valign(gtk::Align::Center).visible(false).build();
    row.add_suffix(&button);
    let shown = Rc::new(Shown {
        row: row.clone(),
        button: button.clone(),
        states,
        help,
        busy: Cell::new(false),
    });
    button.connect_clicked(glib::clone!(
        #[strong]
        shown,
        move |_| shown.ask("setup")
    ));
    window.connect_is_active_notify(glib::clone!(
        #[strong]
        shown,
        move |window| {
            if window.is_active() {
                shown.ask("status");
            }
        }
    ));
    shown.ask("status");
    row
}

struct Shown {
    row: adw::ActionRow,
    button: gtk::Button,
    /// Each state's id, its words, and its action's label when one is due.
    states: Vec<(String, String, Option<String>)>,
    help: String,
    busy: Cell<bool>,
}

impl Shown {
    fn ask(self: &Rc<Self>, argument: &'static str) {
        if self.busy.replace(true) {
            return;
        }
        self.button.set_sensitive(false);
        let shown = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let answer = gio::spawn_blocking(move || run(argument))
                .await
                .unwrap_or_else(|_| Err(String::new()));
            let Some(shown) = shown.upgrade() else { return };
            shown.busy.set(false);
            shown.button.set_sensitive(true);
            match answer {
                Ok(state) => shown.show(&state, None),
                Err(reason) => shown.show("needed", Some(reason)),
            }
        });
    }

    fn show(&self, state: &str, problem: Option<String>) {
        let Some((_, words, action)) = self.states.iter().find(|(id, ..)| id == state) else {
            return;
        };
        let mut lines = vec![self.help.clone(), words.clone()];
        lines.extend(problem.filter(|reason| !reason.is_empty()));
        self.row.set_subtitle(&lines.join("\n"));
        match action {
            Some(label) => {
                self.button.set_label(label);
                self.button.set_visible(true);
                self.row.set_activatable_widget(Some(&self.button));
            }
            None => {
                self.button.set_visible(false);
                self.row.set_activatable_widget(None::<&gtk::Widget>);
            }
        }
    }
}
