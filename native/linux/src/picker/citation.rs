//! The citation and its occurrences. A drag starts on a particular scene.
use super::*;

impl Picker {
    pub(super) fn draw_citation(self: &Rc<Self>, scene: &PickerScene, old: Option<&PickerScene>) {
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
                let strip = bar();
                self.bind_strip(&strip);
                card.append(
                    &gtk::ScrolledWindow::builder()
                        .child(&strip)
                        .vscrollbar_policy(gtk::PolicyType::Never)
                        .propagate_natural_height(true)
                        .build(),
                );
                self.shelf_home.append(&card);
                card
            });
        if !previous.is_some_and(|c| same_preview(c, citation))
            || old.is_some_and(|old| !reply::same_buttons(old, scene, citation.add_page.iter().map(|p| &p.button)))
        {
            let preview = card.first_child().and_downcast::<gtk::Box>().unwrap();
            clear(&preview);
            draw_preview(self, &preview, scene, citation);
            for problem in citation.references.iter().filter_map(|r| r.problem.as_deref()) {
                let issue = label(problem);
                issue.add_css_class("error");
                preview.append(&issue);
            }
        }

        // A newly formatted preview must not dismiss an occurrence menu or
        // reset the horizontal position of a long strip of references.
        let scroll = card.last_child().and_downcast::<gtk::ScrolledWindow>().unwrap();
        scroll.set_visible(!citation.references.is_empty());
        let refs = panels::contents(&scroll).unwrap();
        let focused = focused_index(&refs)
            .and_then(|i| previous?.references.get(i))
            .map(|r| &r.id);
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
            let text = joined([&item.label, item.note.as_deref().unwrap_or_default()], " ");
            let name = label(&text);
            name.set_wrap(false);
            name.set_ellipsize(pango::EllipsizeMode::End);
            if !item.added {
                name.add_css_class("dim-label")
            }
            let chip = if item.menu.is_empty() {
                name.set_focusable(item.added);
                name.upcast::<gtk::Widget>()
            } else {
                let options = gtk::MenuButton::builder().child(&name).css_classes(["flat"]).build();
                let pop = self.menu(scene, &item.menu, PickerSpot::Reference { reference });
                options.set_popover(Some(&pop));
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
                options.add_controller(focus);
                options.upcast()
            };
            chip.set_tooltip_text(Some(&text));
            if item.problem.is_some() {
                chip.add_css_class("error");
            }
            refs.insert_child_after(&chip, last.as_ref());
            last = Some(chip);
        }
        while let Some(extra) = next {
            next = extra.next_sibling();
            refs.remove(&extra);
        }
        // Menu actions carry indices. Once rebuilt, follow the occurrence,
        // even when two occurrences cite the very same paper.
        if let Some(id) = focused
            && let Some(index) = citation.references.iter().position(|r| r.id == *id)
            && focused_index(&refs) != Some(index)
            && let Some(chip) = std::iter::successors(refs.first_child(), gtk::Widget::next_sibling).nth(index)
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

    /// Up and Down move the marked part, as on the Mac. Left and Right are
    /// GTK's own way from part to part.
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
            move |_, x, _| {
                down.set(
                    weak.upgrade()
                        .and_then(|p| Some((p.drawn()?, occurrence_at(&strip, x)?))),
                );
            }
        ));
        let weak = Rc::downgrade(self);
        drag.connect_drag_end(glib::clone!(
            #[weak]
            strip,
            move |drag, x, y| {
                if let Some((at, reference)) = start.take()
                    && let Some((from, _)) = drag.start_point()
                    && y.abs() <= 2. * f64::from(strip.height())
                    && let Some(target) = occurrence_at(&strip, from + x)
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

fn focused_index(strip: &gtk::Box) -> Option<usize> {
    if !strip.root()?.focus()?.is_ancestor(strip) {
        return None;
    }
    let focused = strip.focus_child()?;
    std::iter::successors(strip.first_child(), gtk::Widget::next_sibling).position(|child| child == focused)
}

fn occurrence_at(strip: &gtk::Box, x: f64) -> Option<usize> {
    std::iter::successors(strip.first_child(), gtk::Widget::next_sibling).position(|child| {
        child
            .compute_bounds(strip)
            .is_some_and(|r| (r.x()..r.x() + r.width()).contains(&(x as f32)))
    })
}

fn same_preview(a: &PickerCitationLine, b: &PickerCitationLine) -> bool {
    fn page(p: &PickerCitationLine) -> impl PartialEq + '_ {
        p.add_page
            .as_ref()
            .map(|p| (&p.before, &p.label, &p.after, &p.description, &p.button))
    }
    a.text == b.text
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

fn draw_preview(picker: &Rc<Picker>, card: &gtk::Box, scene: &PickerScene, citation: &PickerCitationLine) {
    if let Some(text) = &citation.replaces {
        card.append(&label(text));
    }
    let line = bar();
    line.set_spacing(design::GAP_GROUP);
    let quote = gtk::Image::from_icon_name("ibis-quote-symbolic");
    quote.set_pixel_size(design::ICON_LEAD);
    quote.add_css_class("ibis-quote");
    line.append(&quote);
    let text = citation.text.as_deref().unwrap_or_default();
    let preview = label(text);
    preview.set_hexpand(true);
    preview.set_lines(2);
    preview.set_ellipsize(pango::EllipsizeMode::End);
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
        let badge = label(count);
        badge.add_css_class("ibis-count");
        badge.add_css_class("caption");
        badge.set_valign(gtk::Align::Center);
        line.append(&badge);
    }
    card.append(&line);
    if let Some(text) = &citation.left_out {
        card.append(&label(text));
    }
}
