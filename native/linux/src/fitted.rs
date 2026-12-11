//! A one-line label that shows the longest of its options that fits, as the
//! Mac's byline does: full authors and venue when there is room, shorter forms
//! when there is not, and the shortest ellipsized last.
use gtk::{glib, pango, prelude::*, subclass::prelude::*};
use std::cell::RefCell;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FittedLabel {
        pub label: gtk::Label,
        pub options: RefCell<Vec<String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for FittedLabel {
        const NAME: &'static str = "IbisFittedLabel";
        type Type = super::FittedLabel;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl ObjectImpl for FittedLabel {
        fn constructed(&self) {
            self.parent_constructed();
            self.label.set_xalign(0.0);
            self.label.set_ellipsize(pango::EllipsizeMode::End);
            self.label.set_parent(&*self.obj());
        }

        fn dispose(&self) {
            self.label.unparent();
        }
    }

    impl WidgetImpl for FittedLabel {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (minimum, natural, baseline_minimum, baseline_natural) = self.label.measure(orientation, for_size);
            if orientation == gtk::Orientation::Vertical {
                return (minimum, natural, baseline_minimum, baseline_natural);
            }
            // As narrow as the ellipsized shortest form, as wide as the longest.
            let widest = self
                .options
                .borrow()
                .iter()
                .map(|option| self.width(option))
                .max()
                .unwrap_or(0);
            (minimum, natural.max(widest), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let chosen = {
                let options = self.options.borrow();
                options
                    .iter()
                    .find(|option| self.width(option) <= width)
                    .or(options.last())
                    .cloned()
                    .unwrap_or_default()
            };
            if self.label.text() != chosen {
                // Changing the text queues a new layout, so it waits for this one to end.
                let label = self.label.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(label) = label.upgrade() {
                        label.set_text(&chosen);
                    }
                });
            }
            self.label.allocate(width, height, baseline, None);
        }
    }

    impl FittedLabel {
        fn width(&self, text: &str) -> i32 {
            self.label.create_pango_layout(Some(text)).pixel_size().0
        }
    }
}

glib::wrapper! {
    pub struct FittedLabel(ObjectSubclass<imp::FittedLabel>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl FittedLabel {
    /// `options` best first; the first that fits shows.
    pub fn new(options: Vec<String>) -> Self {
        let fitted: Self = glib::Object::new();
        fitted.imp().label.set_text(options.first().map_or("", String::as_str));
        fitted.imp().options.replace(options);
        fitted
    }
}
