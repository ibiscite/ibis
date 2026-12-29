//! A whole picker screen, including all the targets of its pointer events.

use super::*;

impl Picker {
    /// Scroll by whole rows. GTK's clamp_page can leave half a tall title above the selection.
    pub(super) fn reveal_row(&self, row: &gtk::ListBoxRow) {
        let Some(view) = self.results.ancestor(gtk::ScrolledWindow::static_type()) else {
            return;
        };
        let Some(adjustment) = self.results.adjustment() else {
            return;
        };
        let Some(bounds) = row.compute_bounds(&view) else {
            return;
        };
        let end = bounds.y() + bounds.height();
        if adjustment.value() == 0. && bounds.y() >= 0. && end <= view.height() as f32 {
            return;
        }
        let mut top = bounds.y();
        if top > 0. {
            for index in (0..row.index()).rev() {
                let Some(previous) = self.results.row_at_index(index).and_then(|r| r.compute_bounds(&view)) else {
                    break;
                };
                if end - previous.y() > (view.height() + view.margin_bottom()) as f32 {
                    break;
                }
                top = previous.y();
                if top <= 0. {
                    break;
                }
            }
        }
        adjustment.set_value(adjustment.value() + f64::from(top));
    }

    pub(super) fn draw(self: &Rc<Self>, scene: Arc<PickerScene>) {
        if self.opening.get() != Some(scene.opening)
            || self
                .scene
                .borrow()
                .as_ref()
                .is_some_and(|old| old.opening == scene.opening && old.number >= scene.number)
        {
            return;
        }
        let old = self.scene.replace(Some(scene.clone()));
        preview_window::picker_changed();
        if let Some(demo) = crate::demo_window::current() {
            demo.observe(old.as_deref(), &scene);
        }
        self.assign_field();
        self.set_status("");
        self.draw_above(&scene);
        self.draw_rows(&scene);
        self.draw_citation(&scene);
        self.draw_footer(&scene);
        self.draw_panel(&scene, old.as_deref());
        if let Some(change) = scene.announcement.as_ref() {
            self.announce_change(&self.search.text(), change);
        }
    }

    fn draw_above(self: &Rc<Self>, scene: &PickerScene) {
        clear(&self.above);
        if !scene.filters.is_empty() {
            let line = adw::WrapBox::builder()
                .child_spacing(design::GAP_TIGHT)
                .line_spacing(design::GAP_TIGHT)
                .build();
            for chip in &scene.filters {
                if let Some(button) = self.button(scene, &chip.button, None) {
                    button.set_label(&chip.label);
                    button.add_css_class("pill");
                    line.append(&button);
                }
            }
            self.above.append(&line);
        }
        if let Some(clue) = &scene.clue {
            let line = bar();
            let words = column();
            words.set_hexpand(true);
            words.append(&heading(&clue.title));
            words.append(&label(&clue.detail));
            line.append(&words);
            self.actions(scene, &line, &clue.buttons);
            self.above.append(&line);
        }
    }

    fn draw_rows(self: &Rc<Self>, scene: &PickerScene) {
        let at = Drawn::from(scene);
        self.results.remove_all();
        let mut index = 0;
        // GTK parents and measures section widgets inside its header callback.
        let weak = Rc::downgrade(self);
        self.results.set_header_func(move |row, _| {
            let Some(picker) = weak.upgrade() else { return };
            let scene = picker.scene.borrow();
            let header = scene
                .as_deref()
                .and_then(|scene| row_header(scene, row.index() as usize));
            row.set_header(header.as_ref());
        });
        for section in &scene.sections {
            for row in &section.rows {
                let menu = scene.row_menus.iter().find(|menu| menu.rows.contains(&index));
                let view = if row.command.is_some() {
                    command_row(row)
                } else {
                    let mark = scene
                        .citation
                        .iter()
                        .flat_map(|line| &line.references)
                        .find(|item| item.added && item.item == row.id);
                    let icon = self
                        .show_item_type
                        .get()
                        .then(|| icons::type_icon(row.kind, row.item_type.as_deref()));
                    let (view, trailing) =
                        reference_row(row, mark.and_then(|item| item.note.as_deref()), icon, mark.is_some());
                    if mark.is_some() {
                        let check = gtk::Image::from_icon_name("object-select-symbolic");
                        check.add_css_class("accent");
                        check.set_tooltip_text(Some(&word("picker-native-cited")));
                        trailing.append(&check);
                    }
                    view
                };
                view.set_focusable(false);
                view.set_activatable(false);
                let tap = gtk::GestureClick::new();
                tap.set_propagation_phase(gtk::PropagationPhase::Capture);
                let weak = Rc::downgrade(self);
                let row = index;
                tap.connect_released(move |tap, _, _, _| {
                    tap.set_state(gtk::EventSequenceState::Claimed);
                    if let Some(picker) = weak.upgrade() {
                        picker.press(at, PickerTouch::Row { row });
                    }
                });
                view.add_controller(tap);
                if let Some(menu) = menu {
                    self.row_menu(scene, &view, &menu.groups, PickerSpot::Row { row });
                }
                self.results.append(&view);
                index += 1;
            }
        }
        if !scene.sections.iter().any(|s| s.heading && !s.rows.is_empty()) {
            let line = bar();
            heading_info(&line, scene);
            if line.first_child().is_some() {
                self.above.append(&line);
            }
        }
        if let Some(row) = scene.marked.and_then(|i| self.results.row_at_index(i as i32)) {
            self.results.select_row(Some(&row));
            self.search
                .update_relation(&[gtk::accessible::Relation::ActiveDescendant(row.upcast_ref())]);
            let weak = row.downgrade();
            self.results.add_tick_callback(glib::clone!(
                #[weak(rename_to=picker)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move |_, _| {
                    if let Some(row) = weak.upgrade() {
                        picker.reveal_row(&row);
                    }
                    glib::ControlFlow::Break
                }
            ));
        } else {
            self.search.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
        }
    }

    fn draw_footer(self: &Rc<Self>, scene: &PickerScene) {
        clear(&self.notice);
        if let Some(say) = scene.says.first() {
            let line = bar();
            line.add_css_class("ibis-action-row");
            let text = label(&say.text);
            text.set_hexpand(true);
            if say.kind == PickerSayKind::Problem {
                text.add_css_class("error")
            }
            line.append(&text);
            for id in say.buttons.iter().chain(&say.close) {
                if let Some(button) = self.button(scene, id, None) {
                    line.append(&button);
                }
            }
            self.notice.append(&line);
        }
        clear(&self.footer);
        let format = label(&scene.format);
        format.set_hexpand(true);
        format.set_wrap(false);
        format.set_ellipsize(pango::EllipsizeMode::End);
        self.footer.append(&format);
        for id in scene.footer.iter().chain(&scene.main) {
            if let Some(button) = self.button(scene, id, None) {
                if scene.main.as_ref() == Some(id) {
                    button.add_css_class("suggested-action")
                }
                self.footer.append(&button);
            }
        }
    }

    pub(super) fn actions(self: &Rc<Self>, scene: &PickerScene, line: &gtk::Box, ids: &[String]) {
        for (index, id) in ids.iter().enumerate() {
            if let Some(button) = self.button(scene, id, None) {
                if index == 0 {
                    button.add_css_class("suggested-action")
                }
                line.append(&button);
            }
        }
    }

    pub(super) fn button(
        self: &Rc<Self>,
        scene: &PickerScene,
        id: &str,
        on: Option<PickerSpot>,
    ) -> Option<gtk::Button> {
        let data = scene.buttons.iter().find(|b| b.id == id)?;
        let button = gtk::Button::new();
        button.set_focus_on_click(false);
        let line = bar();
        if data.checked == Some(true) {
            line.append(&gtk::Image::from_icon_name("object-select-symbolic"));
        } else if let Some(icon) = &data.symbol {
            line.append(&gtk::Image::from_icon_name(icon));
        }
        let narrow = scene.footer.contains(&data.id) || scene.main.as_ref() == Some(&data.id);
        let title = label(if narrow {
            data.short.as_deref().unwrap_or(&data.label)
        } else {
            &data.label
        });
        title.set_hexpand(true);
        line.append(&title);
        if let Some(key) = data.keys.first() {
            let key = label(&keys::shown(key));
            key.add_css_class("caption");
            line.append(&key);
        }
        button.set_child(Some(&line));
        button.update_property(&[gtk::accessible::Property::Label(&data.label)]);
        button.set_tooltip_text(
            data.off
                .as_deref()
                .or(data.description.as_deref())
                .or(Some(&data.label)),
        );
        if data.off.is_some() {
            button.add_css_class("dim-label");
        }
        let at = Drawn::from(scene);
        let id = data.id.clone();
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |button| {
            if let Some(picker) = weak.upgrade() {
                picker.press(at, PickerTouch::Button { id: id.clone(), on });
            }
            if let Some(pop) = button
                .ancestor(gtk::Popover::static_type())
                .and_downcast::<gtk::Popover>()
            {
                pop.popdown()
            }
        });
        Some(button)
    }
}

pub(super) fn column() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED)
}
pub(super) fn bar() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_RELATED)
}
pub(super) fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}
pub(super) fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .build()
}
pub(super) fn heading(text: &str) -> gtk::Label {
    let title = label(text);
    title.add_css_class("heading");
    title.set_accessible_role(gtk::AccessibleRole::Heading);
    title
}

fn row_header(scene: &PickerScene, mut index: usize) -> Option<gtk::Box> {
    let mut first = true;
    for section in scene.sections.iter().filter(|s| !s.rows.is_empty()) {
        if index == 0 && section.heading {
            let line = bar();
            let title = section_header(section.kind, section.title.as_deref().or(section.word.as_deref()));
            title.set_hexpand(true);
            title.set_ellipsize(pango::EllipsizeMode::End);
            line.append(&title);
            if first {
                heading_info(&line, scene);
            }
            if let Some(more) = &section.more {
                line.append(&label(more));
            }
            return Some(line);
        }
        index = index.checked_sub(section.rows.len())?;
        first &= !section.heading;
    }
    None
}

fn heading_info(line: &gtk::Box, scene: &PickerScene) {
    for text in scene.hint.iter().chain(&scene.count) {
        line.append(&label(text));
    }
    if scene.searching {
        line.append(&gtk::Spinner::builder().spinning(true).build());
    }
}
