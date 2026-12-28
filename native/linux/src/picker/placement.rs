//! On X11 the writing window can tell us where to open. Wayland owns placement.
use super::*;
use ibis_core::contract::{
    picker::{PickerBox, PickerPlaceRequest},
    settings::OpeningPlacement,
};

type Size = (i32, i32);

#[derive(Default)]
pub(super) struct Placement {
    pub(super) preference: Cell<Option<OpeningPlacement>>,
    pending: Cell<Option<glib::JoinHandle<()>>>,
    // A shorter frame belongs only to this opening, never to the next one.
    temporary: Cell<Option<(Size, Size)>>,
    position: Cell<Option<gtk::TickCallbackId>>,
}

impl Placement {
    pub(super) fn cancel(&self) {
        if let Some(callback) = self.position.take() {
            callback.remove();
        }
        if let Some(job) = self.pending.take() {
            job.abort();
        }
    }

    pub(super) fn constrained(&self) -> bool {
        self.temporary.get().is_some()
    }
}

impl PickerWindow {
    pub(super) fn present(self: &Rc<Self>, token: Option<&str>) {
        let picker = &self.picker;
        let placement = &picker.placement;
        placement.cancel();
        if self.window.is_visible() || Compositor::current() != Compositor::X11 {
            return self.show_window(token);
        }
        if let Some((placed, original)) = placement.temporary.take()
            && self.window.default_size() == placed
        {
            self.window.set_default_size(original.0, original.1);
        }
        let Some(preference) = placement.preference.get().filter(|_| picker.editor.borrow().is_none()) else {
            return self.show_window(token);
        };
        let display = gtk::prelude::WidgetExt::display(&self.window);
        let scale = gtk::prelude::WidgetExt::scale_factor(&self.window);
        let Some(target) = picker.delivery.focus.writing_window(&display, scale) else {
            return self.show_window(token);
        };

        picker.fit_frame();
        let size = picker.screen_size.get().unwrap_or_else(|| picker.picker_size.get());
        let original = self.window.default_size();
        let weak = Rc::downgrade(self);
        let token = token.map(str::to_owned);
        let hold = self.window.application().map(|app| app.hold());
        placement.pending.set(Some(glib::spawn_future_local(async move {
            let _hold = hold;
            let place = async {
                let sentence = if preference == OpeningPlacement::Sentence {
                    glib::future_with_timeout(Duration::from_millis(75), target.caret())
                        .await
                        .ok()
                        .flatten()
                } else {
                    None
                };
                let document = target.document;
                let area = work_area(&display, sentence.unwrap_or(document))?;
                let request = PickerPlaceRequest {
                    placement: preference,
                    size,
                    area,
                    sentence,
                    document: Some(document),
                    width: original.0.try_into().ok(),
                    height: original.1.try_into().ok(),
                    saved: None,
                };
                engine::system_call(move |stream| stream.request_picker_place(&request))
                    .await
                    .ok()
            };
            let result = glib::future_with_timeout(Duration::from_millis(120), place)
                .await
                .ok()
                .flatten();
            let Some(window) = weak.upgrade() else { return };
            let placement = &window.picker.placement;
            placement.pending.take();
            let Some(result) = result.filter(|_| {
                target.still_focused() && !window.window.is_visible() && window.window.default_size() == original
            }) else {
                return window.show_window(token.as_deref());
            };
            let frame = result.frame;
            let placed = (frame.width, frame.height);
            if placed != original || result.placement == OpeningPlacement::Sentence {
                placement.temporary.set(Some((placed, original)));
                window.window.set_default_size(frame.width, frame.height);
            }
            // A hidden GTK window can still be marked active. Follow the
            // first mapped frame of this opening, never a later focus change.
            let deadline = Instant::now() + Duration::from_millis(120);
            let callback = window.window.add_tick_callback(move |view, _| {
                if Instant::now() < deadline && target.position(view.upcast_ref(), frame).is_continue() {
                    return glib::ControlFlow::Continue;
                }
                if let Some(window) = weak.upgrade() {
                    window.picker.placement.position.take();
                }
                glib::ControlFlow::Break
            });
            placement.position.set(Some(callback));
            window.show_window(token.as_deref());
        })));
    }
}

fn work_area(display: &gdk::Display, anchor: PickerBox) -> Option<PickerBox> {
    let monitors = display.monitors();
    let monitor = (0..monitors.n_items())
        .filter_map(|i| monitors.item(i).and_downcast::<gdk4_x11::X11Monitor>())
        .find(|m| {
            m.geometry()
                .contains_point(anchor.x + anchor.width / 2, anchor.y + anchor.height / 2)
        })?;
    let area = monitor.workarea();
    Some(PickerBox {
        x: area.x(),
        y: area.y(),
        width: area.width(),
        height: area.height(),
    })
}
