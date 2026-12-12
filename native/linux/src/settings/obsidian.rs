//! The Ibis plugin in Obsidian's vaults, as the Mac's Citing pane has it: one
//! row per vault Obsidian lists, with a switch that puts the plugin in or
//! takes it out, and Update for an old copy. The bundled `ibis obsidian` does
//! the work, so nobody needs a terminal; this window only draws its answers.

use super::*;
use serde::Deserialize;

/// One vault as `ibis --json obsidian status` lists it.
#[derive(Clone, Deserialize)]
struct Vault {
    path: String,
    installed: bool,
    /// Its plugin files are this Ibis's.
    current: bool,
    /// Obsidian's list of community plugins turned on names Ibis.
    enabled: bool,
}

#[derive(Deserialize)]
struct Status {
    vaults: Vec<Vault>,
}

impl Vault {
    /// The declared state: an old plugin waits for an update, and one Obsidian
    /// turned off says so, so the switch never claims more than is true.
    fn state(&self) -> &'static str {
        match (self.installed, self.current, self.enabled) {
            (false, _, _) => "off",
            (true, false, _) => "outdated",
            (true, true, true) => "on",
            (true, true, false) => "disabled",
        }
    }

    fn name(&self) -> String {
        Path::new(&self.path)
            .file_name()
            .map_or_else(|| self.path.clone(), |name| name.to_string_lossy().into_owned())
    }
}

/// What `ibis --json obsidian ARGS` answered: the vaults, or the command's reason.
fn run(arguments: Vec<String>) -> Result<Vec<Vault>, String> {
    let binary = std::env::current_exe()
        .map(|path| path.with_file_name("ibis"))
        .map_err(|error| error.to_string())?;
    let output = std::process::Command::new(binary)
        .args(["--json", "obsidian"])
        .args(&arguments)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        // The command words its reason in English (decision 0080), so it stays a detail under ours.
        let said = String::from_utf8_lossy(&output.stderr);
        let reason = said
            .lines()
            .last()
            .unwrap_or_default()
            .trim_start_matches("ibis: ")
            .to_owned();
        return Err(reason);
    }
    Ok(serde_json::from_slice::<Status>(&output.stdout).map_or_else(|_| Vec::new(), |status| status.vaults))
}

struct Vaults {
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    empty: adw::ActionRow,
    states: BTreeMap<&'static str, String>,
    /// The vault being set up or removed, or every vault while an update runs.
    busy: Cell<bool>,
    /// What happened to a vault last, by its path: reopen it, or why it failed.
    notes: RefCell<BTreeMap<String, String>>,
}

/// Settings' Obsidian row: it opens the vaults, read only when the person looks.
pub fn row(declared: &Row, words: &BTreeMap<&'static str, String>, window: &adw::Window) -> adw::ActionRow {
    let row = action_row(declared, words);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
    let states = match &declared.control {
        Control::Status { states } => states
            .iter()
            .map(|state| (state.id, words[state.text].clone()))
            .collect(),
        _ => BTreeMap::new(),
    };
    let (title, help) = (words[declared.label].clone(), words[declared.help_line].clone());
    row.connect_activated(glib::clone!(
        #[weak]
        window,
        move |_| open(&window, &title, &help, states.clone())
    ));
    row
}

fn open(window: &adw::Window, title: &str, help: &str, states: BTreeMap<&'static str, String>) {
    let group = adw::PreferencesGroup::builder().description(help).build();
    let empty = adw::ActionRow::builder()
        .title(word("settings-obsidian-none"))
        .title_lines(0)
        .use_markup(false)
        .build();
    group.add(&empty);
    let vaults = Rc::new(Vaults {
        group,
        rows: RefCell::default(),
        empty,
        states,
        busy: Cell::new(false),
        notes: RefCell::default(),
    });
    let page = adw::PreferencesPage::new();
    page.add(&vaults.group);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(title)
        .content_width(560)
        .content_height(480)
        .child(&toolbar)
        .build();
    dialog.present(Some(window));
    vaults.ask(vec!["status".into()], None);
    // The rows hold the list weakly; the dialog keeps it for as long as it is open.
    dialog.connect_closed(move |_| drop(Rc::clone(&vaults)));
}

impl Vaults {
    /// Runs the command off the main thread, then draws the vaults it lists.
    /// `vault` is the one a setup or removal is for, noted with its outcome.
    fn ask(self: &Rc<Self>, arguments: Vec<String>, vault: Option<(String, bool)>) {
        if self.busy.replace(true) {
            return;
        }
        self.each(|row| row.set_sensitive(false));
        let vaults = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let answer = gio::spawn_blocking(move || run(arguments)).await;
            let Some(vaults) = vaults.upgrade() else { return };
            vaults.busy.set(false);
            let answer = answer.unwrap_or_else(|_| Err(String::new()));
            if let Some((path, on)) = vault {
                let note = match &answer {
                    Ok(_) if on => Some(word("settings-obsidian-reopen")),
                    Ok(_) => None,
                    Err(reason) => Some(failed(reason)),
                };
                vaults.notes.borrow_mut().remove(&path);
                if let Some(note) = note {
                    vaults.notes.borrow_mut().insert(path, note);
                }
                // A setup or removal answers without the list: read it again.
                vaults.ask(vec!["status".into()], None);
                return;
            }
            match answer {
                Ok(listed) => vaults.draw(&listed),
                Err(reason) => {
                    vaults.empty.set_title(&failed(&reason));
                    vaults.each(|row| row.set_sensitive(true));
                }
            }
        });
    }

    fn each(&self, mut act: impl FnMut(&adw::ActionRow)) {
        for row in self.rows.borrow().iter() {
            act(row);
        }
    }

    fn draw(self: &Rc<Self>, listed: &[Vault]) {
        for row in self.rows.take() {
            self.group.remove(&row);
        }
        self.empty.set_visible(listed.is_empty());
        let mut rows = Vec::new();
        for vault in listed {
            let row = adw::ActionRow::builder()
                .title(vault.name())
                .tooltip_text(&vault.path)
                .use_markup(false)
                .subtitle_lines(0)
                .build();
            let mut lines = vec![self.states.get(vault.state()).cloned().unwrap_or_default()];
            lines.extend(self.notes.borrow().get(&vault.path).cloned());
            row.set_subtitle(&lines.join("\n"));
            if vault.installed && !vault.current {
                let update = gtk::Button::builder()
                    .label(word("settings-obsidian-update"))
                    .valign(gtk::Align::Center)
                    .build();
                let path = vault.path.clone();
                update.connect_clicked(glib::clone!(
                    #[weak(rename_to = vaults)]
                    self,
                    move |_| vaults.ask(vec!["update".into()], Some((path.clone(), false)))
                ));
                row.add_suffix(&update);
            }
            let switch = gtk::Switch::builder()
                .active(vault.installed)
                .valign(gtk::Align::Center)
                .tooltip_text(vault.name())
                .build();
            let path = vault.path.clone();
            switch.connect_state_set(glib::clone!(
                #[weak(rename_to = vaults)]
                self,
                #[upgrade_or]
                glib::Propagation::Stop,
                move |_, on| {
                    let action = if on { "setup" } else { "remove" };
                    vaults.ask(
                        vec![action.into(), "--vault".into(), path.clone()],
                        Some((path.clone(), on)),
                    );
                    glib::Propagation::Proceed
                }
            ));
            row.add_suffix(&switch);
            row.set_activatable_widget(Some(&switch));
            self.group.add(&row);
            rows.push(row);
        }
        self.rows.replace(rows);
    }
}

/// Why a vault could not change, with the command's own reason beneath.
fn failed(reason: &str) -> String {
    let said = word("settings-obsidian-failed");
    if reason.is_empty() {
        said
    } else {
        format!("{said}\n{reason}")
    }
}
