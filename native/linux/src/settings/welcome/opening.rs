//! Only the unattended opening has a clock. The question and the desk
//! wait for a key, a click or an answer from the real picker.
use super::*;
use std::time::Duration;

impl Welcome {
    pub(super) fn skip_opening(&self) -> bool {
        !self.window.settings().is_gtk_enable_animations()
            || gio::SettingsSchemaSource::default()
                .and_then(|source| source.lookup("org.gnome.desktop.a11y.applications", true))
                .filter(|schema| schema.has_key("screen-reader-enabled"))
                .is_some_and(|schema| {
                    gio::Settings::new_full(&schema, gio::SettingsBackend::NONE, None).boolean("screen-reader-enabled")
                })
    }

    pub(super) fn build_dock(self: &Rc<Self>, medium: &adw::Breakpoint, narrow: &adw::Breakpoint) {
        let layout = self.dock.layout_manager().unwrap();
        let grids = [(medium, 3), (narrow, 2)];
        for (point, _) in grids {
            point.add_setter(&self.dock, "column-homogeneous", Some(&true.to_value()));
        }
        // In three rows the native button height provides the vertical spacing.
        narrow.add_setter(&self.dock, "row-spacing", Some(&0u32.to_value()));
        for (index, place) in self.declaration.onboarding.places.iter().enumerate() {
            let id = place.id;
            let name = self.text(place.title);
            let content = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_TIGHT);
            // Without its icon the name stays in the middle of a taller button.
            content.set_valign(gtk::Align::Center);
            let icon = symbol_small(paper::icon(id));
            self.wide_only(&icon);
            content.append(&icon);
            let caption = label(name);
            // Allow a space in an app name to break, but never measure the
            // fixed toolbar as a column of single characters.
            caption.set_wrap_mode(gtk::pango::WrapMode::Word);
            caption.set_xalign(0.5);
            caption.set_justify(gtk::Justification::Center);
            content.append(&caption);
            let button = gtk::Button::builder()
                .css_classes(["flat", "ibis-writing-place"])
                .child(&content)
                .receives_default(true)
                .build();
            button.update_property(&[gtk::accessible::Property::Label(name)]);
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = view)]
                self,
                move |_| view.act(Action::Choose { place: id })
            ));
            // Let GTK prelight on hover. The page follows keyboard focus,
            // so moving the pointer cannot redirect Return or Orca.
            button.connect_has_focus_notify(glib::clone!(
                #[weak(rename_to = view)]
                self,
                move |button| {
                    if button.has_focus()
                        && let Some(pages) = view.sheet.child().and_downcast::<gtk::Stack>()
                    {
                        pages.set_visible_child_name(&format!("{id:?}"));
                    }
                }
            ));
            // Keep the same buttons in reading order as the columns change.
            let index = index as i32;
            self.dock.attach(&button, index, 0, 1, 1);
            let cell = layout.layout_child(&button);
            for (point, columns) in grids {
                point.add_setter(&cell, "column", Some(&(index % columns).to_value()));
                point.add_setter(&cell, "row", Some(&(index / columns).to_value()));
            }
        }
        // Adwaita unmaps the content at a breakpoint, then tabs into the first
        // button on remap. Keep the app the person was previewing instead.
        let pending = Rc::new(Cell::new(None));
        self.window.connect_current_breakpoint_notify(glib::clone!(
            #[weak(rename_to = view)]
            self,
            #[strong]
            pending,
            move |_| pending.set(view.dock.focus_child())
        ));
        self.dock.connect_map(move |_| {
            if let Some(button) = pending.take() {
                glib::idle_add_local_once(move || {
                    if button.is_mapped() {
                        button.grab_focus();
                    }
                });
            }
        });
        let arrows = gtk::EventControllerKey::new();
        arrows.set_propagation_phase(gtk::PropagationPhase::Capture);
        arrows.connect_key_pressed(glib::clone!(
            #[weak(rename_to = view)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                if !(modifiers & gtk::accelerator_get_default_mod_mask()).is_empty() {
                    return glib::Propagation::Proceed;
                }
                let right = if view.dock.direction() == gtk::TextDirection::Rtl {
                    -1
                } else {
                    1
                };
                let (dx, dy) = match key {
                    gdk::Key::Left => (-right, 0),
                    gdk::Key::Right => (right, 0),
                    gdk::Key::Up => (0, -1),
                    gdk::Key::Down => (0, 1),
                    _ => return glib::Propagation::Proceed,
                };
                if let Some(current) = view.dock.focus_child() {
                    let (column, row, _, _) = view.dock.query_child(&current);
                    if let Some(next) = view.dock.child_at(column + dx, row + dy) {
                        next.grab_focus();
                    }
                }
                glib::Propagation::Stop
            }
        ));
        self.dock.add_controller(arrows);
    }

    pub(super) fn opening(self: &Rc<Self>, state: &WelcomeState) {
        let spec = &self.declaration.onboarding;
        self.skip.set_label(self.text(spec.opening.skip));
        self.skip.set_visible(!state.question);
        if !state.question {
            self.window.set_default_widget(Some(&self.skip));
            self.skip.grab_focus();
            self.scene_frame();
            return;
        }
        self.title.set_text(self.text(spec.opening.question));
        self.window.set_default_widget(None::<&gtk::Widget>);
        let pages = gtk::Stack::builder().hhomogeneous(false).vhomogeneous(false).build();
        let motion = !self.skip_opening();
        if motion {
            pages.set_transition_type(gtk::StackTransitionType::Crossfade);
            pages.set_transition_duration(160);
        }
        let selected = state.place.unwrap_or(spec.opening.sample_place);
        let mut button = self.dock.first_child();
        for place in &spec.places {
            let landing = motion && state.first_run && state.place.is_none() && place.id == selected;
            pages.add_named(&self.paper(place, None, landing), Some(&format!("{:?}", place.id)));
            if place.id == selected {
                pages.set_visible_child_name(&format!("{selected:?}"));
                if let Some(button) = &button {
                    button.grab_focus();
                }
            }
            button = button.and_then(|widget| widget.next_sibling());
        }
        self.sheet.set_child(Some(&pages));
    }

    pub(super) fn pause(&self) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
    }

    pub(super) fn play(self: &Rc<Self>) {
        if self.timer.borrow().is_none() && self.state.borrow().as_ref().is_some_and(|s| s.opening && !s.question) {
            self.scene_frame();
        }
    }

    fn scene_frame(self: &Rc<Self>) {
        let spec = &self.declaration.onboarding;
        let words = &spec.opening;
        let index = self.scene.get();
        if self.skip_opening() || index >= 3 + spec.places.len() {
            // A settings change can arrive on the first frame, during Start.
            glib::idle_add_local_once(glib::clone!(
                #[weak(rename_to = view)]
                self,
                move || {
                    if view.state.borrow().as_ref().is_some_and(|s| s.opening && !s.question) {
                        view.act(Action::Question);
                    }
                }
            ));
            return;
        }
        let frame = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_SECTION);
        let title = match index {
            0 => {
                let bird = symbol_small(crate::icons::SYMBOLIC_NAME);
                bird.set_pixel_size(WELCOME_MARK as i32);
                bird.add_css_class("ibis-mark");
                frame.append(&bird);
                words.idea
            }
            1 | 2 => {
                if index == 1
                    && let Some(keys) = self.keys.borrow().as_ref()
                {
                    let cap = label(keys);
                    cap.set_halign(gtk::Align::Center);
                    cap.add_css_class("ibis-keycap");
                    frame.append(&cap);
                }
                let shelf = gtk::Grid::builder()
                    .row_spacing(design::GAP_RELATED)
                    .column_spacing(design::GAP_RELATED)
                    .column_homogeneous(true)
                    .build();
                for (i, paper) in words
                    .shelf
                    .iter()
                    .filter(|paper| index == 1 || paper.chosen)
                    .enumerate()
                {
                    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
                    card.add_css_class("card");
                    card.add_css_class("ibis-state-card");
                    let name = label(paper.title);
                    name.add_css_class("heading");
                    let byline = label(&format!("{} · {}", paper.author, paper.year));
                    byline.add_css_class("caption");
                    card.append(&name);
                    card.append(&byline);
                    shelf.attach(&card, i as i32 % 2, i as i32 / 2, 1, 1);
                }
                if index == 2 {
                    let width = WELCOME_WIDTH * crate::layout_tokens::WELCOME_SIDE_PERCENT / 100;
                    frame.append(&adw::Clamp::builder().maximum_size(width as i32).child(&shelf).build());
                } else {
                    frame.append(&shelf);
                }
                if index == 1 { words.kept } else { words.found }
            }
            _ => {
                let place = &spec.places[index - 3];
                frame.append(&self.paper(place, None, false));
                words.everywhere
            }
        };
        self.title.set_text(self.text(title));
        self.sheet.set_child(Some(&frame));
        let duration = if index < 3 { 1900 } else { 1100 };
        self.timer.replace(Some(glib::timeout_add_local_once(
            Duration::from_millis(duration),
            glib::clone!(
                #[weak(rename_to = view)]
                self,
                move || {
                    view.timer.take();
                    view.scene.set(view.scene.get() + 1);
                    view.scene_frame();
                }
            ),
        )));
    }
}
