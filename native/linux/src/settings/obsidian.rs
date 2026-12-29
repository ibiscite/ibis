//! Read vaults only when the person opens the list.
use super::*;

pub fn row(declared: &Row, words: &BTreeMap<&'static str, String>, window: &adw::Window) -> adw::ActionRow {
    let row = action_row(declared, words);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
    let (title, help) = (words[declared.label].clone(), words[declared.help_line].clone());
    row.connect_activated(glib::clone!(
        #[weak]
        window,
        move |_| {
            let group = adw::PreferencesGroup::builder().description(&help).build();
            let dialog = integration_dialog(&title, &group);
            let view = Rc::new(Vaults {
                group,
                rows: RefCell::default(),
                focus: Focus::default(),
            });
            dialog.present(Some(&window));
            view.ask(IntegrationAction::ObsidianStatus {});
            dialog.connect_closed(move |_| drop(Rc::clone(&view)));
        }
    ));
    row
}

struct Vaults {
    group: adw::PreferencesGroup,
    rows: RefCell<Vec<adw::ActionRow>>,
    focus: Focus,
}

impl Vaults {
    fn ask(self: &Rc<Self>, action: IntegrationAction) {
        if !self.group.is_sensitive() {
            return;
        }
        let focused = self.focus.current(&self.group);
        self.group.set_sensitive(false);
        let view = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = integration(action).await;
            let Some(view) = view.upgrade() else { return };
            view.group.set_sensitive(true);
            view.focus.controls.borrow_mut().clear();
            for row in view.rows.take() {
                view.group.remove(&row)
            }
            let mut rows = Vec::new();
            for line in result
                .problem
                .into_iter()
                .chain([result.status])
                .filter(|s| !s.is_empty())
            {
                rows.push(
                    adw::ActionRow::builder()
                        .title(line)
                        .title_lines(0)
                        .use_markup(false)
                        .build(),
                );
            }
            for vault in result.vaults {
                let row = adw::ActionRow::builder()
                    .title(&vault.name)
                    .tooltip_text(&vault.path)
                    .subtitle(format!("{}\n{}", vault.path, vault.status))
                    .subtitle_lines(0)
                    .use_markup(false)
                    .build();
                if let Some(update) = vault.update {
                    let button = gtk::Button::builder()
                        .label(update.label)
                        .valign(gtk::Align::Center)
                        .build();
                    button.connect_clicked(glib::clone!(
                        #[weak]
                        view,
                        move |_| view.ask(update.action.clone())
                    ));
                    view.focus.track(&vault.path, 1, &button);
                    row.add_suffix(&button);
                }
                let switch = gtk::Switch::builder()
                    .active(vault.installed)
                    .valign(gtk::Align::Center)
                    .tooltip_text(vault.name)
                    .build();
                switch.connect_state_set(glib::clone!(
                    #[weak]
                    view,
                    #[upgrade_or]
                    glib::Propagation::Stop,
                    move |_, _| {
                        view.ask(vault.toggle.clone());
                        glib::Propagation::Stop
                    }
                ));
                view.focus.track(&vault.path, 0, &switch);
                row.add_suffix(&switch);
                row.set_activatable_widget(Some(&switch));
                rows.push(row);
            }
            for row in &rows {
                view.group.add(row)
            }
            view.rows.replace(rows);
            if view.group.root().is_some_and(|root| root.focus().is_none()) {
                view.focus.restore(focused);
            }
        });
    }
}
