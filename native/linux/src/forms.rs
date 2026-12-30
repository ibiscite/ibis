//! Words typed in a form are nowhere else, so Ibis stays open over them.

use crate::word;
use adw::prelude::*;
use gtk::{gdk, gio, glib};

const TYPED: &str = "ibis-typed";
const WORKING: &str = "ibis-working";
const HELD: &str = "ibis-held";

/// Counts what a person types in `entry`. Call it once the entry holds its first text.
pub(crate) fn watch(entry: &(impl IsA<gtk::Editable> + IsA<gtk::Widget>)) {
    entry.connect_changed(|entry| typed(entry));
}

/// [`watch`], for text of several lines.
pub(crate) fn watch_text(view: &gtk::TextView) {
    view.buffer().connect_changed(glib::clone!(
        #[weak]
        view,
        move |_| typed(&view)
    ));
}

fn typed(widget: &impl IsA<gtk::Widget>) {
    let dialog = widget.ancestor(adw::Dialog::static_type());
    let Some(dialog) = dialog.and_downcast::<adw::Dialog>().filter(|d| !d.has_css_class(TYPED)) else {
        return;
    };
    dialog.add_css_class(TYPED);
    // Closing the window closes its form first, before any handler of ours, and Escape does the
    // same. A form that can't close asks here instead.
    dialog.set_can_close(false);
    dialog.connect_close_attempt(|dialog| {
        if !working(dialog)
            && let Some(window) = dialog.root().and_downcast::<gtk::Window>()
        {
            hold_in(&window);
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        dialog,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            cancel(&dialog);
            glib::Propagation::Stop
        }
    ));
    if let Some(child) = dialog.child() {
        child.add_controller(keys);
    }
    // GNOME then asks before it signs out, and gives this reason.
    if let Some(app) = gio::Application::default().and_downcast::<gtk::Application>() {
        let window = dialog.root().and_downcast::<gtk::Window>();
        let reason = word("home-form-open");
        let cookie = app.inhibit(window.as_ref(), gtk::ApplicationInhibitFlags::LOGOUT, Some(&reason));
        if cookie != 0 {
            dialog.connect_closed(move |_| app.uninhibit(cookie));
        }
    }
}

/// Cancel in a form: what was typed in it goes. A form at work is asked to stop first.
pub(crate) fn cancel(dialog: &adw::Dialog) {
    if working(dialog) {
        dialog.close();
    } else {
        dialog.force_close();
    }
}

/// Whether something the form asked for is still under way, so that it can't close.
pub(crate) fn working(dialog: &adw::Dialog) -> bool {
    dialog.has_css_class(WORKING)
}

/// Sets [`working`].
pub(crate) fn set_working(dialog: &adw::Dialog, working: bool) {
    if working {
        dialog.add_css_class(WORKING);
    } else {
        dialog.remove_css_class(WORKING);
    }
    dialog.set_can_close(!working && !dialog.has_css_class(TYPED));
}

/// Brings a form with typed words to the front, says in it what to do, and tells whether there was one.
pub(crate) fn hold() -> bool {
    let windows = gtk::Window::list_toplevels().into_iter();
    // Each has to be looked at: a second form can be open in another window.
    windows.filter_map(|w| w.downcast::<gtk::Window>().ok()).any(|w| hold_in(&w))
}

/// [`hold`], for the forms of one window.
pub(crate) fn hold_in(window: &gtk::Window) -> bool {
    let Some(window) = window.downcast_ref::<adw::ApplicationWindow>() else {
        return false;
    };
    let dialogs = window.dialogs();
    let mut open = (0..dialogs.n_items()).filter_map(|at| dialogs.item(at).and_downcast::<adw::Dialog>());
    let Some(dialog) = open.find(|dialog| dialog.has_css_class(TYPED)) else {
        return false;
    };
    let reason = word("home-form-open");
    if let Some(view) = dialog.child().and_downcast::<adw::ToolbarView>()
        && !view.has_css_class(HELD)
    {
        view.add_css_class(HELD);
        view.add_top_bar(&adw::Banner::builder().title(&reason).use_markup(false).revealed(true).build());
    }
    window.present();
    window.upcast_ref::<gtk::Widget>().announce(&reason, gtk::AccessibleAnnouncementPriority::High);
    true
}
