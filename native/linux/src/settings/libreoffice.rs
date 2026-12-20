//! LibreOffice asks for consent in its own window. Refresh when we come back.
use super::*;

pub fn row(declared: &Row, words: &BTreeMap<&'static str, String>, window: &adw::Window) -> adw::ActionRow {
    let row = action_row(declared, words);
    let button = gtk::Button::builder().valign(gtk::Align::Center).visible(false).build();
    row.add_suffix(&button);
    let view = Rc::new(View {
        row: row.clone(),
        button: button.clone(),
        help: words[declared.help_line].clone(),
        action: RefCell::default(),
        busy: Cell::new(false),
    });
    button.connect_clicked(glib::clone!(
        #[weak]
        view,
        move |_| {
            if let Some(action) = view.action.take() {
                view.ask(action)
            }
        }
    ));
    row.connect_map(glib::clone!(
        #[weak]
        view,
        move |_| view.ask(IntegrationAction::LibreOfficeStatus {})
    ));
    window.connect_is_active_notify(move |window| {
        if window.is_active() && view.row.is_mapped() {
            view.ask(IntegrationAction::LibreOfficeStatus {});
        }
    });
    row
}

struct View {
    row: adw::ActionRow,
    button: gtk::Button,
    help: String,
    action: RefCell<Option<IntegrationAction>>,
    busy: Cell<bool>,
}

impl View {
    fn ask(self: &Rc<Self>, action: IntegrationAction) {
        if self.busy.replace(true) {
            return;
        }
        self.button.set_sensitive(false);
        let view = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = integration(action).await;
            let Some(view) = view.upgrade() else { return };
            view.busy.set(false);
            view.button.set_sensitive(true);
            let mut lines = vec![view.help.clone(), result.status];
            lines.extend(result.problem);
            view.row.set_subtitle(&lines.join("\n"));
            view.button.set_visible(result.button.is_some());
            if let Some(due) = result.button {
                view.button.set_label(&due.label);
                view.action.replace(Some(due.action));
                view.row.set_activatable_widget(Some(&view.button));
            } else {
                view.row.set_activatable_widget(None::<&gtk::Widget>);
            }
        });
    }
}
