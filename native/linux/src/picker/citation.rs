//! The citation and its occurrences. A drag starts on a particular scene.
use super::*;

impl Picker {
    pub(super) fn draw_citation(self: &Rc<Self>, scene: &PickerScene, old: Option<&PickerScene>) {
        if old.is_none() || scene.citation.is_none() {
            self.shelf_expanded.set(false);
        }
        let Some(citation) = &scene.citation else {
            clear(&self.shelf_home);
            return;
        };
        let previous = old.and_then(|s| s.citation.as_ref());
        let card = self
            .shelf_home
            .first_child()
            .and_downcast::<gtk::Box>()
            .unwrap_or_else(|| {
                let card = column();
                card.add_css_class("card");
                card.add_css_class("ibis-shelf");
                card.set_margin_top(design::GAP_TIGHT);
                card.set_margin_bottom(design::GAP_TIGHT);
                let preview = column();
                self.bind_drag(&preview, None);
                card.append(&preview);
                let strip = column();
                strip.set_spacing(design::GAP_TIGHT);
                self.bind_strip(&strip);
                card.append(
                    &gtk::ScrolledWindow::builder()
                        .child(&strip)
                        .hscrollbar_policy(gtk::PolicyType::Never)
                        .propagate_natural_height(true)
                        .max_content_height(144)
                        .build(),
                );
                self.shelf_home.append(&card);
                card
            });
        // A newly formatted preview must not dismiss an occurrence menu or
        // reset the position of a long list of references.
        let scroll = card.last_child().and_downcast::<gtk::ScrolledWindow>().unwrap();
        let refs = panels::contents(&scroll).unwrap();
        let focused = focused_index(&refs)
            .and_then(|i| previous?.references.get(i))
            .map(|r| &r.id);
        if old.map(editing) != Some(editing(scene))
            || !previous.is_some_and(|c| same_preview(c, citation))
            || old.is_some_and(|old| !reply::same_buttons(old, scene, citation.add_page.iter().map(|p| &p.button)))
        {
            let preview = scroll.prev_sibling().and_downcast::<gtk::Box>().unwrap();
            clear(&preview);
            // Chosen references stay folded while formatting. An incomplete
            // search draft must still show which references it matched.
            let expanded = !can_disclose(citation) || self.shelf_expanded.get();
            // Keep the live citation beside the editor, without a second list of its parts.
            scroll.set_visible(!editing(scene) && expanded && !citation.references.is_empty());
            draw_preview(self, &preview, scene, citation, &scroll);
            for problem in citation.references.iter().filter_map(|r| r.problem.as_deref()) {
                let issue = label(problem);
                issue.add_css_class("error");
                preview.append(&issue);
            }
        }
        let mut next = refs.first_child();
        let mut last = None;
        for (reference, item) in citation.references.iter().enumerate() {
            if let Some(old) = old
                && let Some(before) = previous.and_then(|c| c.references.get(reference))
                && before.id == item.id
                && before.label == item.label
                && before.note == item.note
                && before.added == item.added
                && before.problem == item.problem
                && before.menu == item.menu
                && reply::same_menu(old, scene, &item.menu)
            {
                last = next;
                next = last.as_ref().and_then(gtk::Widget::next_sibling);
                continue;
            }
            if let Some(replaced) = next {
                next = replaced.next_sibling();
                refs.remove(&replaced);
            }
            let content = bar();
            content.set_hexpand(true);
            let icon = gtk::Image::from_icon_name(if item.added {
                "object-select-symbolic"
            } else {
                "text-x-generic-symbolic"
            });
            icon.set_accessible_role(gtk::AccessibleRole::Presentation);
            if item.added {
                icon.add_css_class("accent");
            }
            content.append(&icon);
            let title = label(&item.label);
            title.set_hexpand(true);
            title.set_lines(2);
            title.set_ellipsize(pango::EllipsizeMode::End);
            content.append(&title);
            // Distinguish repeated citations even when the title is shortened.
            if let Some(note) = item.note.as_deref().filter(|note| !note.is_empty()) {
                let locator = chip_label(note, 12);
                locator.add_css_class("ibis-count");
                locator.set_valign(gtk::Align::Center);
                content.append(&locator);
            }
            let text = joined([&item.label, item.note.as_deref().unwrap_or_default()], " · ");
            let row = bar();
            row.set_spacing(design::GAP_TIGHT);
            let spot = PickerSpot::Reference { reference };
            let chip: gtk::Widget = if item
                .menu
                .iter()
                .any(|group| group.buttons.iter().any(|id| id == "details"))
                && let Some(button) = self.button(scene, "details", Some(spot))
            {
                button.set_child(Some(&content));
                button.set_hexpand(true);
                button.set_has_frame(item.added);
                button.set_focus_on_click(true);
                button.upcast()
            } else {
                content.set_focusable(item.added);
                content.upcast()
            };
            chip.set_tooltip_text(Some(&text));
            chip.update_property(&[gtk::accessible::Property::Label(&text)]);
            if item.added {
                chip.update_property(&[gtk::accessible::Property::Description(&word("picker-native-cited"))]);
            }
            if item.problem.is_some() {
                chip.add_css_class("error");
            }
            row.append(&chip);
            let mut commands = item.menu.clone();
            for group in &mut commands {
                group.buttons.retain(|id| id != "details");
            }
            commands.retain(|group| !group.buttons.is_empty());
            if !commands.is_empty() {
                let name = joined([word("picker-commands").as_str(), &text], " · ");
                let options = gtk::MenuButton::builder()
                    .icon_name("view-more-symbolic")
                    .has_frame(item.added)
                    .tooltip_text(&name)
                    .build();
                options.update_property(&[gtk::accessible::Property::Label(&name)]);
                let pop = self.menu(scene, &commands, spot);
                options.set_popover(Some(&pop));
                row.append(&options);
            }
            if !item.menu.is_empty() {
                let focus = gtk::EventControllerFocus::new();
                let weak = Rc::downgrade(self);
                let id = item.id.clone();
                focus.connect_enter(move |_| {
                    let Some(picker) = weak.upgrade() else { return };
                    let current = picker.scene.borrow().clone();
                    if let Some(scene) = current.as_deref()
                        && scene
                            .citation
                            .as_ref()
                            .and_then(|c| c.references.get(reference))
                            .is_some_and(|r| r.id == id)
                    {
                        picker.press(
                            Drawn::new(scene, &picker),
                            PickerTouch::Button {
                                id: "focus-reference".into(),
                                on: Some(PickerSpot::Reference { reference }),
                            },
                        );
                    }
                });
                row.add_controller(focus);
            }
            refs.insert_child_after(&row, last.as_ref());
            last = Some(row.upcast());
        }
        while let Some(extra) = next {
            next = extra.next_sibling();
            refs.remove(&extra);
        }
        // Menu actions carry indices. Once rebuilt, follow the occurrence,
        // even when two occurrences cite the very same paper.
        if scroll.is_visible()
            && let Some(id) = focused
            && let Some(index) = citation.references.iter().position(|r| r.id == *id)
            && focused_index(&refs) != Some(index)
            && let Some(chip) = self.citation_chip(index)
        {
            chip.grab_focus();
        }
    }

    pub(super) fn citation_strip(&self) -> Option<gtk::Box> {
        let scroll = self
            .shelf_home
            .first_child()?
            .last_child()?
            .downcast::<gtk::ScrolledWindow>()
            .ok()?;
        panels::contents(&scroll)
    }

    pub(super) fn focused_citation<'a>(&self, scene: &'a PickerScene) -> Option<&'a str> {
        let index = focused_index(&self.citation_strip()?)?;
        Some(&scene.citation.as_ref()?.references.get(index)?.id)
    }

    pub(super) fn citation_chip(&self, index: usize) -> Option<gtk::Widget> {
        std::iter::successors(self.citation_strip()?.first_child(), gtk::Widget::next_sibling)
            .nth(index)?
            .first_child()
    }

    /// Up and Down reorder the focused part. Tab moves between parts.
    pub(super) fn move_chip(&self, scene: &PickerScene, key: gdk::Key) -> Option<PickerTouch> {
        let strip = self.citation_strip()?;
        let reference = focused_index(&strip)?;
        let item = scene.citation.as_ref()?.references.get(reference)?;
        item.added.then_some(PickerTouch::Reorder {
            reference,
            steps: if key == gdk::Key::Down { 1 } else { -1 },
        })
    }

    fn bind_strip(self: &Rc<Self>, strip: &gtk::Box) {
        // Only the preview drags out. Moving a chip reorders the strip.
        let drag = gtk::GestureDrag::new();
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        let start = Rc::new(Cell::new(None));
        let down = start.clone();
        let weak = Rc::downgrade(self);
        drag.connect_drag_begin(glib::clone!(
            #[weak]
            strip,
            move |drag, _, y| {
                if drag
                    .current_event_device()
                    .is_some_and(|device| device.source() == gdk::InputSource::Touchscreen)
                {
                    down.set(None);
                    return;
                }
                down.set(
                    weak.upgrade()
                        .and_then(|p| Some((p.drawn()?, occurrence_at(&strip, y)?))),
                );
            }
        ));
        let weak = Rc::downgrade(self);
        drag.connect_drag_end(glib::clone!(
            #[weak]
            strip,
            move |drag, x, y| {
                if let Some((at, reference)) = start.take()
                    && let Some((_, from)) = drag.start_point()
                    && x.abs() <= 2. * f64::from(strip.width())
                    && let Some(target) = occurrence_at(&strip, from + y)
                    && target != reference
                    && let Some(picker) = weak.upgrade()
                {
                    picker.press(
                        at,
                        PickerTouch::Reorder {
                            reference,
                            steps: target as i32 - reference as i32,
                        },
                    );
                }
            }
        ));
        strip.add_controller(drag);
    }
}

// Speak the actual displayed order together with the engine's confirmation.
pub(super) fn new_order(before: &PickerCitationLine, after: &PickerCitationLine) -> Option<String> {
    fn ids(line: &PickerCitationLine) -> Vec<&str> {
        line.references
            .iter()
            .filter(|r| r.added)
            .map(|r| r.id.as_str())
            .collect()
    }
    let mut old = ids(before);
    let mut new = ids(after);
    if old == new {
        return None;
    }
    old.sort_unstable();
    new.sort_unstable();
    (old == new).then(|| {
        after
            .references
            .iter()
            .filter(|r| r.added)
            .map(|r| joined([&r.label, r.note.as_deref().unwrap_or_default()], " "))
            .collect::<Vec<_>>()
            .join(", ")
    })
}

fn chip_label(text: &str, columns: i32) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .single_line_mode(true)
        .max_width_chars(columns)
        .ellipsize(pango::EllipsizeMode::End)
        .build()
}

fn focused_index(strip: &gtk::Box) -> Option<usize> {
    if !strip.root()?.focus()?.is_ancestor(strip) {
        return None;
    }
    let focused = strip.focus_child()?;
    std::iter::successors(strip.first_child(), gtk::Widget::next_sibling).position(|child| child == focused)
}

fn occurrence_at(strip: &gtk::Box, y: f64) -> Option<usize> {
    std::iter::successors(strip.first_child(), gtk::Widget::next_sibling).position(|child| {
        child
            .compute_bounds(strip)
            .is_some_and(|r| (r.y()..r.y() + r.height()).contains(&(y as f32)))
    })
}

fn editing(scene: &PickerScene) -> bool {
    matches!(scene.panel, Some(PickerPanel::Details { .. }))
}

fn can_disclose(line: &PickerCitationLine) -> bool {
    line.count.is_some()
        && !line.references.is_empty()
        && (line.references.iter().all(|reference| reference.added)
            || line.text.as_ref().is_some_and(|text| !text.is_empty())
                && line.references.iter().all(|reference| reference.problem.is_none()))
}

fn same_preview(a: &PickerCitationLine, b: &PickerCitationLine) -> bool {
    fn page(p: &PickerCitationLine) -> impl PartialEq + '_ {
        p.add_page
            .as_ref()
            .map(|p| (&p.before, &p.label, &p.after, &p.description, &p.button))
    }
    a.references.is_empty() == b.references.is_empty()
        && can_disclose(a) == can_disclose(b)
        && a.text == b.text
        && a.display == b.display
        && a.writing == b.writing
        && a.count == b.count
        && a.replaces == b.replaces
        && a.left_out == b.left_out
        && page(a) == page(b)
        && a.references
            .iter()
            .filter_map(|r| r.problem.as_ref())
            .eq(b.references.iter().filter_map(|r| r.problem.as_ref()))
}

fn draw_preview(
    picker: &Rc<Picker>,
    card: &gtk::Box,
    scene: &PickerScene,
    citation: &PickerCitationLine,
    scroll: &gtk::ScrolledWindow,
) {
    if let Some(text) = &citation.replaces {
        card.append(&label(text));
    }
    let line = bar();
    line.set_spacing(design::GAP_GROUP);
    let quote = gtk::Image::from_icon_name("ibis-quote-symbolic");
    quote.set_accessible_role(gtk::AccessibleRole::Presentation);
    quote.set_pixel_size(design::ICON_LEAD);
    quote.add_css_class("ibis-quote");
    line.append(&quote);
    let text = citation.text.as_deref().unwrap_or_default();
    let preview = label(text);
    preview.add_css_class("title-3");
    preview.set_tooltip_text(Some(text));
    preview.set_hexpand(true);
    preview.set_lines(2);
    preview.set_ellipsize(pango::EllipsizeMode::Middle);
    if let Some(page) = &citation.add_page
        && scene.buttons.iter().any(|b| b.id == page.button)
    {
        // A link keeps the page in the exact place and style of the formatted
        // runs. Handle it locally so GTK never hands it to a browser.
        let link = format!(
            r##"<a href="#" title="{}">{}</a>"##,
            glib::markup_escape_text(&page.description),
            glib::markup_escape_text(&page.label),
        );
        // Adding a page can change the syntax of a key format. Keep the
        // literal citation if inserting the link would swallow any words.
        let words = |c: &char| c.is_alphanumeric();
        let with_link = page.before.iter().chain(&page.after).flat_map(|r| r.text.chars());
        if with_link.filter(words).eq(text.chars().filter(words)) {
            preview.set_markup(&format!(
                "{}{link}{}",
                runs_markup(page.before.iter()),
                runs_markup(page.after.iter())
            ));
        } else {
            preview.set_markup(&format!("{}  {link}", glib::markup_escape_text(text)));
        }
        let down = picker.pointer_scene(&preview);
        let weak = Rc::downgrade(picker);
        let id = page.button.clone();
        preview.connect_activate_link(move |_, _| {
            if let Some(picker) = weak.upgrade()
                && let Some(at) = down.take().or_else(|| picker.drawn())
            {
                picker.press(
                    at,
                    PickerTouch::Button {
                        id: id.clone(),
                        on: None,
                    },
                );
            }
            glib::Propagation::Stop
        });
    } else if let Some(markup) = citation.display.as_ref().and_then(|tree| display_markup(tree, text)) {
        preview.set_markup(&markup);
    }
    line.append(&preview);
    if citation.writing {
        line.append(&gtk::Spinner::builder().spinning(true).build());
    }
    if let Some(count) = &citation.count {
        if !editing(scene) && can_disclose(citation) {
            let content = adw::ButtonContent::builder().label(count).build();
            let toggle = gtk::ToggleButton::builder()
                .child(&content)
                .css_classes(["flat"])
                .valign(gtk::Align::Center)
                .active(scroll.get_visible())
                .build();
            let picker = Rc::downgrade(picker);
            let scroll = scroll.clone();
            let preview = preview.clone();
            let update = move |button: &gtk::ToggleButton| {
                let expanded = button.is_active();
                content.set_icon_name(if expanded {
                    "pan-up-symbolic"
                } else {
                    "pan-down-symbolic"
                });
                button.update_state(&[gtk::accessible::State::Expanded(Some(expanded))]);
                preview.set_lines(if expanded { 5 } else { 2 });
                scroll.set_visible(expanded);
            };
            update(&toggle);
            toggle.connect_toggled(move |button| {
                if let Some(picker) = picker.upgrade() {
                    picker.shelf_expanded.set(button.is_active());
                    update(button);
                }
            });
            line.append(&toggle);
        } else {
            let badge = label(count);
            badge.add_css_class("ibis-count");
            badge.set_xalign(0.5);
            badge.set_valign(gtk::Align::Center);
            line.append(&badge);
        }
    }
    if !text.is_empty() || citation.writing || citation.count.is_some() || citation.add_page.is_some() {
        card.append(&line);
    }
    if let Some(text) = &citation.left_out {
        card.append(&label(text));
    }
}
