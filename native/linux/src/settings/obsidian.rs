//! Read vaults only when the person opens the list.
use super::*;

pub fn row(declared: &Row, words: &BTreeMap<&'static str, String>, window: &adw::Window) -> adw::ActionRow {
    let row = action_row(declared, words);
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row.set_activatable(true);
    let (title, help) = (words[declared.label].clone(), words[declared.help_line].clone());
    let weak = window.downgrade();
    row.connect_activated(move |_| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let group = adw::PreferencesGroup::builder().description(&help).build();
        let dialog = integration_dialog(&title, &group);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .css_classes(["boxed-list"])
            .build();
        group.add(&list);
        let view = Rc::new(Vaults {
            list,
            focus: Focus::default(),
        });
        dialog.present(Some(&window));
        view.ask(IntegrationAction::ObsidianStatus {});
        dialog.connect_closed(move |_| view.list.remove_all());
    });
    row
}

struct Vaults {
    list: gtk::ListBox,
    focus: Focus,
}

impl Vaults {
    fn ask(self: &Rc<Self>, action: IntegrationAction) {
        if !self.list.is_sensitive() {
            return;
        }
        let focused = self.focus.current(&self.list);
        self.list.set_sensitive(false);
        let view = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = integration(action).await;
            let Some(view) = view.upgrade() else { return };
            view.list.set_sensitive(true);
            view.focus.controls.borrow_mut().clear();
            view.list.remove_all();
            for line in result
                .problem
                .into_iter()
                .chain([result.status])
                .filter(|s| !s.is_empty())
            {
                view.list.append(
                    &adw::ActionRow::builder()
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
                    let button = action_button(&update.label);
                    clicked(&button, &view, move |view| view.ask(update.action.clone()));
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
                view.list.append(&row);
            }
            if view.list.root().is_some_and(|root| root.focus().is_none()) {
                view.focus.restore(focused);
            }
        });
    }
}
