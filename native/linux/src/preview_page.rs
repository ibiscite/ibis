//! Draw a PDF tile and its overlays with GTK. Coordinates sent to the
//! engine use the cropped, rotated page's top-left origin.
use adw::prelude::*;
use glib::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gdk, glib};
use ibis_engine::preview::{PageInfo, PageText, PixelRect, PreviewRect, Tile, TranscriptSelection};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

mod raster {
    use super::*;
    use gdk::subclass::prelude::*;

    #[derive(Default)]
    pub struct Raster {
        pub width: Cell<u32>,
        pub height: Cell<u32>,
        pub logical_width: Cell<i32>,
        pub logical_height: Cell<i32>,
        pub tiles: RefCell<HashMap<PixelRect, gdk::MemoryTexture>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Raster {
        const NAME: &'static str = "IbisPreviewRaster";
        type Type = super::Raster;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for Raster {}

    impl PaintableImpl for Raster {
        fn flags(&self) -> gdk::PaintableFlags {
            gdk::PaintableFlags::STATIC_SIZE
        }

        fn intrinsic_width(&self) -> i32 {
            self.logical_width.get()
        }

        fn intrinsic_height(&self) -> i32 {
            self.logical_height.get()
        }

        fn intrinsic_aspect_ratio(&self) -> f64 {
            f64::from(self.logical_width.get()) / f64::from(self.logical_height.get().max(1))
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            let Some(snapshot) = snapshot.downcast_ref::<gtk::Snapshot>() else {
                return;
            };
            let x = (width / f64::from(self.width.get().max(1))) as f32;
            let y = (height / f64::from(self.height.get().max(1))) as f32;
            for (clip, texture) in self.tiles.borrow().iter() {
                snapshot.append_texture(
                    texture,
                    &gtk::graphene::Rect::new(
                        clip.x as f32 * x,
                        clip.y as f32 * y,
                        clip.width as f32 * x,
                        clip.height as f32 * y,
                    ),
                );
            }
        }
    }
}

glib::wrapper! {
    pub struct Raster(ObjectSubclass<raster::Raster>) @implements gdk::Paintable;
}

/// GTK coordinates are logical pixels, while the renderer's clip is in
/// device pixels. Clip tiles independently to the viewport at any zoom.
fn visible_tiles(full: PixelRect, x: f64, y: f64, width: f64, height: f64) -> Vec<PixelRect> {
    const SIDE: u32 = 1024;
    let x0 = (x.max(0.0) as u32 / SIDE) * SIDE;
    let y0 = (y.max(0.0) as u32 / SIDE) * SIDE;
    let x1 = ((x + width).ceil() as u32).min(full.width);
    let y1 = ((y + height).ceil() as u32).min(full.height);
    let mut out = Vec::new();
    for y in (y0..y1).step_by(SIDE as usize) {
        for x in (x0..x1).step_by(SIDE as usize) {
            out.push(PixelRect {
                x,
                y,
                width: SIDE.min(full.width - x),
                height: SIDE.min(full.height - y),
            });
        }
    }
    out
}

pub enum SelectionInput {
    Clear,
    Unmapped,
    Drag((i32, i32), (i32, i32)),
    Transcript(TranscriptSelection),
}

impl SelectionInput {
    pub fn transcript(text: &PageText, bounds: Option<std::ops::Range<usize>>) -> Self {
        match bounds {
            None => Self::Clear,
            Some(range) => TranscriptSelection::new(text, range).map_or(Self::Unmapped, Self::Transcript),
        }
    }
}

/// Where each color goes on a page.
type Highlights = Vec<(gdk::RGBA, Vec<PreviewRect>)>;

pub struct Page {
    pub widget: gtk::Box,
    canvas: gtk::Overlay,
    raster: Raster,
    full: PixelRect,
    scale: u32,
    width: i32,
    height: i32,
    marks: Rc<RefCell<[Vec<PreviewRect>; 2]>>,
    /// The highlights saved in Zotero, each in its own color.
    saved: Rc<RefCell<Highlights>>,
    overlay: gtk::DrawingArea,
    text: gtk::TextView,
    info: PageInfo,
}

impl Page {
    pub fn new(info: PageInfo, title: &str, width: i32, scale: u32) -> Option<Self> {
        let (full, _) = Tile {
            page: info.page,
            scale,
            clip: Some(PixelRect {
                x: 0,
                y: 0,
                width: 1,
                height: 1,
            }),
        }
        .layout(&info)
        .ok()?;
        let height = (f64::from(width) * f64::from(info.height) / f64::from(info.width))
            .round()
            .max(1.0);
        if height > 32_000.0 {
            return None;
        }
        let height = height as i32;
        let raster: Raster = glib::Object::new();
        raster.imp().width.set(full.width);
        raster.imp().height.set(full.height);
        raster.imp().logical_width.set(width);
        raster.imp().logical_height.set(height);
        let picture = gtk::Picture::builder()
            .paintable(&raster)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .content_fit(gtk::ContentFit::Fill)
            .can_shrink(true)
            .build();
        let overlay = gtk::DrawingArea::builder()
            .accessible_role(gtk::AccessibleRole::Presentation)
            .can_target(false)
            .build();
        let canvas = gtk::Overlay::builder()
            .child(&picture)
            .halign(gtk::Align::Center)
            .css_classes(["ibis-preview-paper"])
            .build();
        canvas.set_direction(gtk::TextDirection::Ltr);
        canvas.set_size_request(width, height);
        canvas.add_overlay(&overlay);

        let widget = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .accessible_role(gtk::AccessibleRole::Group)
            .build();
        widget.update_property(&[gtk::accessible::Property::Label(title)]);
        widget.append(&canvas);

        // A native selectable text view presents the engine's reading order,
        // including to Orca. The bitmap and overlay are presentational.
        let text = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .editable(false)
            .cursor_visible(true)
            .build();
        let marks = Rc::new(RefCell::new([Vec::<PreviewRect>::new(), Vec::new()]));
        let saved = Rc::new(RefCell::new(Highlights::new()));
        let (draws, highlights) = (Rc::clone(&marks), Rc::clone(&saved));
        let (width_pt, height_pt) = (f64::from(info.width), f64::from(info.height));
        overlay.set_draw_func(move |area, context, width, height| {
            let x = f64::from(width) / width_pt;
            let y = f64::from(height) / height_pt;
            let fill = |color: &gdk::RGBA, opacity: f64, rects: &[PreviewRect]| {
                context.set_source_rgba(
                    f64::from(color.red()),
                    f64::from(color.green()),
                    f64::from(color.blue()),
                    opacity,
                );
                for rect in rects {
                    context.rectangle(
                        f64::from(rect.left) * x,
                        f64::from(rect.top) * y,
                        f64::from(rect.right - rect.left) * x,
                        f64::from(rect.bottom - rect.top) * y,
                    );
                }
                let _ = context.fill();
            };
            for (color, rects) in highlights.borrow().iter() {
                fill(color, 0.4, rects);
            }
            for (layer, opacity) in draws.borrow().iter().zip([0.22, 0.42]) {
                fill(&area.color(), opacity, layer);
            }
        });

        Some(Self {
            widget,
            canvas,
            raster,
            full,
            scale,
            width,
            height,
            marks,
            saved,
            overlay,
            text,
            info,
        })
    }

    pub fn logical_height(&self) -> i32 {
        self.height
    }

    pub fn discard_tiles(&self) {
        if !self.raster.imp().tiles.borrow().is_empty() {
            self.raster.imp().tiles.borrow_mut().clear();
            self.raster.invalidate_contents();
        }
    }

    pub fn scale(&self) -> u32 {
        self.scale
    }

    pub fn visible_tiles(&self, x: f64, y: f64, width: f64, height: f64) -> Vec<PixelRect> {
        let horizontal = f64::from(self.full.width) / f64::from(self.width);
        let vertical = f64::from(self.full.height) / f64::from(self.height);
        let visible = visible_tiles(
            self.full,
            x * horizontal,
            y * vertical,
            width * horizontal,
            height * vertical,
        );
        let mut loaded = self.raster.imp().tiles.borrow_mut();
        let prior = loaded.len();
        loaded.retain(|clip, _| visible.contains(clip));
        let invalidate = loaded.len() != prior;
        let needed = visible.into_iter().filter(|clip| !loaded.contains_key(clip)).collect();
        drop(loaded);
        if invalidate {
            self.raster.invalidate_contents();
        }
        needed
    }

    pub fn show_tile(&self, clip: PixelRect, bytes: Vec<u8>) -> bool {
        let Some(texture) = texture(clip, bytes) else {
            return false;
        };
        self.raster.imp().tiles.borrow_mut().insert(clip, texture);
        self.raster.invalidate_contents();
        true
    }

    pub fn show_text(
        &self,
        text: PageText,
        empty: &str,
        label: &str,
        select: impl Fn(SelectionInput) + 'static,
        expanded: impl Fn(bool) + 'static,
    ) {
        let buffer = self.text.buffer();
        buffer.set_text(if text.text.trim().is_empty() { empty } else { &text.text });
        let transcript = gtk::ScrolledWindow::builder()
            .child(&self.text)
            .height_request(180)
            .min_content_height(180)
            .max_content_height(180)
            .propagate_natural_height(true)
            .build();
        let reveal = gtk::Expander::builder().label(label).build();
        reveal.connect_expanded_notify(move |reveal| {
            // Collapsed, GTK keeps Tab in a child that is no longer in the window.
            reveal.set_child(reveal.is_expanded().then_some(&transcript));
            expanded(reveal.is_expanded());
        });
        self.widget.append(&reveal);

        // GtkTextView exposes GtkAccessibleText. Its native keyboard selection
        // also feeds the same engine geometry as a gesture over the PDF.
        let view = self.text.downgrade();
        buffer.connect_mark_set(move |buffer, _, mark| {
            if !mark
                .name()
                .as_deref()
                .is_some_and(|name| matches!(name, "insert" | "selection_bound"))
            {
                return;
            }
            let bounds = buffer
                .selection_bounds()
                .map(|(start, end)| start.offset() as usize..end.offset() as usize);
            // GTK also ends a selection when words are selected elsewhere. That is
            // not this reader's choice, and a comparison still needs the passage.
            if bounds.is_none() && view.upgrade().is_some_and(|view| !view.has_focus()) {
                return;
            }
            select(SelectionInput::transcript(&text, bounds));
        });
    }

    pub fn show_highlights(&self, saved: Highlights) {
        self.saved.replace(saved);
        self.overlay.queue_draw();
    }

    pub fn show_marks(&self, matches: Vec<PreviewRect>, active: Vec<PreviewRect>) {
        self.marks.replace([matches, active]);
        self.overlay.queue_draw();
    }

    pub fn connect_selection(
        &self,
        begin: impl Fn() -> Option<u64> + 'static,
        select: impl Fn(u64, SelectionInput, i32, gdk::ModifierType) + 'static,
    ) {
        let presses = Rc::new(Cell::new(1));
        let clicks = gtk::GestureClick::builder().button(gdk::BUTTON_PRIMARY).build();
        let count = presses.clone();
        clicks.connect_pressed(move |_, times, _, _| count.set(times));
        self.canvas.add_controller(clicks);
        let gesture = gtk::GestureDrag::builder().button(gdk::BUTTON_PRIMARY).build();
        let turn = Rc::new(Cell::new(None));
        let page_width = f64::from(self.info.width);
        let page_height = f64::from(self.info.height);
        let point = move |canvas: &gtk::Widget, x: f64, y: f64| {
            (
                (x * page_width / f64::from(canvas.width().max(1))).clamp(0., page_width) as i32,
                (y * page_height / f64::from(canvas.height().max(1))).clamp(0., page_height) as i32,
            )
        };
        let started = turn.clone();
        gesture.connect_drag_begin(move |gesture, x, y| {
            if let Some(canvas) = gesture.widget() {
                started.set(begin().map(|id| (id, point(&canvas, x, y), x, y)));
            }
        });
        let cancelled = turn.clone();
        let select = Rc::new(select);
        let cancel = select.clone();
        gesture.connect_cancel(move |_, _| {
            if let Some((id, origin, ..)) = cancelled.take() {
                cancel(id, SelectionInput::Drag(origin, origin), 1, gdk::ModifierType::empty());
            }
        });
        gesture.connect_drag_end(move |gesture, dx, dy| {
            let Some((id, from, x, y)) = turn.take() else { return };
            let Some(canvas) = gesture.widget() else {
                return select(id, SelectionInput::Drag(from, from), 1, gdk::ModifierType::empty());
            };
            let times = presses.replace(1);
            let input = SelectionInput::Drag(from, point(&canvas, x + dx, y + dy));
            select(id, input, times, gesture.current_event_state());
        });
        self.canvas.add_controller(gesture);
    }
}

pub fn texture(clip: PixelRect, bytes: Vec<u8>) -> Option<gdk::MemoryTexture> {
    (clip.byte_len()? == bytes.len()).then(|| {
        gdk::MemoryTexture::new(
            clip.width as i32,
            clip.height as i32,
            gdk::MemoryFormat::B8g8r8a8,
            &glib::Bytes::from_owned(bytes),
            clip.width as usize * 4,
        )
    })
}
