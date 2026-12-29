//! A pointer gesture asks the engine for the citation at its starting
//! position. Only the matching grant can start a system drag.
use super::*;
use ibis_core::contract::picker::PickerDragResult;

impl Picker {
    pub(super) fn bind_drag(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let gesture = gtk::GestureDrag::new();
        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
        let start = Rc::new(Cell::new(None));
        let down = start.clone();
        let weak = Rc::downgrade(self);
        gesture.connect_drag_begin(move |gesture, x, y| {
            down.set(weak.upgrade().and_then(|picker| {
                picker.pending_drag.take();
                // Leave finger scrolling to the list.
                if gesture
                    .device()
                    .is_some_and(|d| d.source() == gdk::InputSource::Touchscreen)
                    || picker.composing.get()
                {
                    return None;
                }
                let row = if gesture.widget()?.is::<gtk::ListBox>() {
                    Some(picker.result_at(x, y)?)
                } else {
                    None
                };
                Some((picker.drawn()?, row))
            }));
        });
        let weak = Rc::downgrade(self);
        gesture.connect_drag_update(move |gesture, dx, dy| {
            if let Some(widget) = gesture.widget()
                && widget.drag_check_threshold(0, 0, dx as i32, dy as i32)
                && let Some((at, row)) = start.take()
                && let Some(picker) = weak.upgrade()
            {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                let provider = glib::uuid_string_random().to_string();
                picker.pending_drag.replace(Some((provider.clone(), gesture.clone())));
                picker.press(at, PickerTouch::Drag { row, provider });
            }
        });
        let weak = Rc::downgrade(self);
        gesture.connect_drag_end(move |gesture, _, _| {
            if let Some(picker) = weak.upgrade() {
                picker.pending_drag.borrow_mut().take_if(|(_, held)| held == gesture);
            }
        });
        widget.add_controller(gesture);
    }

    pub(super) fn start_drag(self: &Rc<Self>, provider: &str, content: &PickerDragResult) -> bool {
        let Some((_, gesture)) = self.pending_drag.borrow_mut().take_if(|(id, _)| id == provider) else {
            return false;
        };
        // A release or cancellation while the engine was answering must
        // never turn into a drag on the next press.
        if !gesture.is_active() || !gesture.is_recognized() || content.text.contains('\0') {
            return false;
        }
        let (Some(device), Some(surface), Some((dx, dy))) = (
            gesture.device(),
            self.search.native().and_then(|native| native.surface()),
            gesture.offset(),
        ) else {
            return false;
        };
        // GtkDragSource::prepare is synchronous. Start through GDK once
        // we know exactly which representations the engine supplied.
        let data = citation_content(&content.text, content.html.as_deref(), content.rtf.as_deref());
        let outside = Outside::new(self);
        let Some(drag) = gdk::Drag::begin(&surface, &device, &data, gdk::DragAction::COPY, -dx, -dy) else {
            return false;
        };
        // GDK owns the release now. The next press starts a new sequence.
        gesture.reset();
        drag.add_weak_ref_notify_local(move || drop(outside));
        drag.connect_cancel(|drag, _| drag.drop_done(false));
        drag.connect_dnd_finished(|drag| drag.drop_done(true));
        let preview = label(&content.text);
        preview.set_wrap(false);
        preview.set_max_width_chars(42);
        preview.set_ellipsize(pango::EllipsizeMode::End);
        preview.add_css_class("card");
        preview.add_css_class("ibis-shelf");
        gtk::DragIcon::for_drag(&drag).set_child(Some(&preview));
        drag.set_hotspot(-8, -8);
        true
    }
}
