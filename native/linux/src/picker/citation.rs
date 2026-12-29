//! The citation and its occurrences. A drag starts on a particular scene.
use super::*;

impl Picker {
    pub(super) fn draw_citation(self: &Rc<Self>, scene: &PickerScene) {
        clear(&self.shelf_home);
        let Some(citation) = &scene.citation else { return };
        let card = column();
        card.add_css_class("card");
        card.add_css_class("ibis-shelf");
        card.add_css_class("ibis-state-card");
        card.set_margin_top(design::GAP_TIGHT);
        card.set_margin_bottom(design::GAP_TIGHT);
        if let Some(text) = &citation.replaces {
            card.append(&label(text));
        }
        let line = bar();
        let quote = gtk::Image::from_icon_name("ibis-quote-symbolic");
        quote.set_pixel_size(design::ICON_LEAD);
        quote.add_css_class("ibis-quote");
        line.append(&quote);
        let text = citation.text.as_deref().unwrap_or_default();
        let preview = label(text);
        preview.set_hexpand(true);
        preview.set_lines(2);
        preview.set_ellipsize(pango::EllipsizeMode::End);
        if let Some(page) = &citation.add_page {
            preview.set_markup(&format!(
                "{}{}{}",
                runs_markup(page.before.iter()),
                glib::markup_escape_text(&page.label),
                runs_markup(page.after.iter())
            ));
            preview.set_tooltip_text(Some(&page.description));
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
            line.append(&badge);
        }
        card.append(&line);
        if let Some(text) = &citation.left_out {
            card.append(&label(text));
        }

        let refs = bar();
        for (reference, item) in citation.references.iter().enumerate() {
            let text = joined([&item.label, item.note.as_deref().unwrap_or_default()], " ");
            let name = label(&text);
            name.set_wrap(false);
            name.set_ellipsize(pango::EllipsizeMode::End);
            if !item.added {
                name.add_css_class("dim-label")
            }
            let chip = if item.menu.is_empty() {
                name.upcast::<gtk::Widget>()
            } else {
                let options = gtk::MenuButton::builder().child(&name).css_classes(["flat"]).build();
                let pop = self.menu(scene, &item.menu, PickerSpot::Reference { reference });
                options.set_popover(Some(&pop));
                options.upcast()
            };
            chip.set_tooltip_text(Some(&text));
            if let Some(problem) = &item.problem {
                chip.add_css_class("error");
                let issue = label(problem);
                issue.add_css_class("error");
                card.append(&issue);
            }
            refs.append(&chip);
            if citation.references.len() > 1 {
                // Drag only within this strip. Never offer reference data to a different app.
                let drag = gtk::GestureDrag::new();
                drag.set_propagation_phase(gtk::PropagationPhase::Capture);
                let at = Drawn::from(scene);
                let weak = Rc::downgrade(self);
                drag.connect_drag_end(glib::clone!(
                    #[weak]
                    refs,
                    #[weak]
                    chip,
                    move |drag, x, y| {
                        let Some((start, _)) = drag.start_point() else { return };
                        let Some(bounds) = chip.compute_bounds(&refs) else {
                            return;
                        };
                        let end = bounds.x() + (start + x) as f32;
                        if y.abs() > 2. * f64::from(bounds.height()) {
                            return;
                        }
                        let target =
                            std::iter::successors(refs.first_child(), gtk::Widget::next_sibling).position(|child| {
                                child
                                    .compute_bounds(&refs)
                                    .is_some_and(|r| end >= r.x() && end < r.x() + r.width())
                            });
                        if let Some(target) = target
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
                chip.add_controller(drag);
            }
        }
        if refs.first_child().is_some() {
            card.append(
                &gtk::ScrolledWindow::builder()
                    .child(&refs)
                    .vscrollbar_policy(gtk::PolicyType::Never)
                    .propagate_natural_height(true)
                    .build(),
            );
        }
        self.shelf_home.append(&card);
    }
}
