//! A live editor or popup must keep its GTK ancestors. Re-grabbing focus
//! after unparenting cannot recover an input method or an open list.
use adw::prelude::*;

pub fn active(widget: &impl IsA<gtk::Widget>) -> bool {
    let widget = widget.as_ref();
    widget
        .root()
        .and_then(|root| root.focus())
        .is_some_and(|focus| focus == *widget || focus.is_ancestor(widget))
        || popup(widget).is_some()
}

pub(crate) fn popup(widget: &gtk::Widget) -> Option<gtk::Popover> {
    if !widget.is_mapped() {
        return None;
    }
    if let Some(popover) = widget.downcast_ref::<gtk::Popover>() {
        return Some(popover.clone());
    }
    std::iter::successors(widget.first_child(), gtk::Widget::next_sibling).find_map(|child| popup(&child))
}

/// Call while callbacks are blocked. Preserve the model and the popup's
/// keyboard position when only the surrounding screen changed.
pub fn choices(row: &adw::ComboRow, labels: &[&str], selected: u32) {
    let model = row.model().and_downcast::<gtk::StringList>();
    if model.is_none() {
        // Space on the combo belongs to the row, ahead of list selection.
        // The popup's search field and list handle their own keystrokes.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = row.downgrade();
        keys.connect_key_pressed(move |_, key, _, mods| {
            if key == gtk::gdk::Key::space
                && (mods & gtk::accelerator_get_default_mod_mask()).is_empty()
                && let Some(row) = weak.upgrade()
                && row.is_focus()
                && popup(row.upcast_ref()).is_none()
            {
                adw::prelude::ActionRowExt::activate(&row);
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        row.add_controller(keys);
        row.set_expression(Some(&gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            None::<&gtk::Expression>,
            "string",
        )));
        row.set_enable_search(labels.len() > 8);
        row.set_model(Some(&gtk::StringList::new(labels)));
    } else if let Some(model) = model
        && (model.n_items() as usize != labels.len()
            || labels
                .iter()
                .enumerate()
                .any(|(i, label)| model.string(i as u32).as_deref() != Some(*label)))
    {
        let open = popup(row.upcast_ref());
        row.set_enable_search(labels.len() > 8);
        model.splice(0, model.n_items(), labels);
        if let Some(popover) = open {
            if !popover.is_visible() && !labels.is_empty() {
                popover.popup();
            }
            row.upcast_ref::<gtk::Widget>().announce(
                &format!("{} · {}", row.title(), crate::word("home-change-changed")),
                gtk::AccessibleAnnouncementPriority::High,
            );
        }
    }
    if row.selected() != selected {
        row.set_selected(selected);
    }
}
