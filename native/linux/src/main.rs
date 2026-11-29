mod engine;

use adw::prelude::*;
use engine::{Preview, Process, Reply, Row, State, Stream, Turn};
use gtk::{gdk, gio, glib};
use ibis_core::contract::ItemRef;
use ibis_core::destination::PASTE_DEADLINE_MS;
use ibis_engine::catalogue;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

fn word(id: &str) -> String {
    catalogue::text(id, None, &[]).unwrap_or_default()
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let file = match arguments.as_slice() {
        [] => None,
        [path] => match engine::absolute_filename(path) {
            Ok(path) => Some(path),
            Err(_) => {
                eprintln!("The library path must be valid UTF-8.");
                return ExitCode::FAILURE;
            }
        },
        _ => {
            eprintln!("Usage: ibis-gtk [BIBTEX_FILE]");
            return ExitCode::FAILURE;
        }
    };
    let app = adw::Application::builder()
        .application_id("org.ibiscite.Ibis.Development")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| Picker::open(app, file.clone()));
    app.run_with_args(&["ibis-gtk"]).into()
}

enum Input {
    Search(String),
    Move(i32),
    Highlight(ItemRef),
    Copy,
}

struct Picker {
    search: gtk::Entry,
    results: gtk::ListBox,
    preview: gtk::Label,
    status: gtk::Label,
    copy: gtk::Button,
    toast: adw::ToastOverlay,
    process: RefCell<Option<Process>>,
    stream: Cell<Option<Stream>>,
    rows: RefCell<Vec<Row>>,
    pending: RefCell<VecDeque<Input>>,
    ticket: RefCell<Option<Preview>>,
    library_status: RefCell<String>,
    accept_row_input: Cell<bool>,
    closed: Cell<bool>,
}

impl Picker {
    fn open(app: &adw::Application, file: Option<String>) {
        let search_label = word("picker-search-label");
        let search = gtk::Entry::builder().placeholder_text(&search_label).build();
        search.update_property(&[gtk::accessible::Property::Label(&search_label)]);
        search.set_icon_activatable(gtk::EntryIconPosition::Primary, false);
        search.set_icon_tooltip_text(gtk::EntryIconPosition::Secondary, Some(&word("picker-clear-search")));
        search.connect_icon_release(|search, position| {
            if position == gtk::EntryIconPosition::Secondary {
                search.set_text("");
                search.grab_focus();
            }
        });
        let style = adw::StyleManager::default();
        set_search_mark(&search, style.is_dark());
        style.connect_dark_notify(glib::clone!(
            #[weak]
            search,
            move |style| set_search_mark(&search, style.is_dark())
        ));
        let results = gtk::ListBox::builder()
            .activate_on_single_click(false)
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["boxed-list"])
            .build();
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&results)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();

        results.set_adjustment(Some(&scrolled.vadjustment()));

        let preview = gtk::Label::builder().wrap(true).xalign(0.0).hexpand(true).build();
        let status = gtk::Label::builder().wrap(true).xalign(0.0).build();
        let copy = gtk::Button::builder()
            .label(word("picker-native-copy-citation"))
            .sensitive(false)
            .css_classes(["suggested-action"])
            .build();
        let delivery = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        delivery.append(&preview);
        delivery.append(&copy);

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&search);
        content.append(&scrolled);
        content.append(&status);
        content.append(&delivery);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        let toast = adw::ToastOverlay::new();
        toast.set_child(Some(&toolbar));
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("Ibis")
            .default_width(560)
            .default_height(420)
            .content(&toast)
            .build();
        let picker = Rc::new(Self {
            search,
            results,
            preview,
            status,
            copy,
            toast,
            process: RefCell::new(None),
            stream: Cell::new(None),
            rows: RefCell::new(Vec::new()),
            pending: RefCell::new(VecDeque::new()),
            ticket: RefCell::new(None),
            library_status: RefCell::new(String::new()),
            accept_row_input: Cell::new(false),
            closed: Cell::new(false),
        });
        picker.bind(&window);
        window.present();
        picker.search.grab_focus();

        match Process::start() {
            Ok((process, stream)) => {
                picker.process.replace(Some(process));
                picker.request(Turn::Open(file), stream);
            }
            Err(_) => picker.disconnected(),
        }
    }

    fn bind(self: &Rc<Self>, window: &adw::ApplicationWindow) {
        self.search.connect_changed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |search| {
                let clear = (!search.text().is_empty()).then_some("edit-clear-symbolic");
                search.set_icon_from_icon_name(gtk::EntryIconPosition::Secondary, clear);
                picker.search_changed();
            }
        ));
        self.search.connect_activate(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Copy)
        ));
        self.copy.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_| picker.enqueue(Input::Copy)
        ));
        self.results.connect_row_selected(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(item) = row.and_then(|row| picker.row_id(row)) {
                    picker.enqueue(Input::Highlight(item));
                }
            }
        ));
        self.results.connect_row_activated(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            move |_, row| {
                if let Some(item) = picker.row_id(row) {
                    picker.enqueue(Input::Highlight(item));
                    picker.enqueue(Input::Copy);
                }
            }
        ));

        let arrows = gtk::EventControllerKey::new();
        arrows.set_propagation_phase(gtk::PropagationPhase::Capture);
        arrows.connect_key_pressed(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                if modifiers.intersects(
                    gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::ALT_MASK,
                ) {
                    return glib::Propagation::Proceed;
                }
                let step = match key {
                    gdk::Key::Up => -1,
                    gdk::Key::Down => 1,
                    _ => return glib::Propagation::Proceed,
                };
                picker.enqueue(Input::Move(step));
                glib::Propagation::Stop
            }
        ));
        self.search.add_controller(arrows);

        let picker = Rc::clone(self);
        window.connect_close_request(move |_| {
            picker.closed.set(true);
            drop(picker.stream.take());
            if let Some(process) = picker.process.take() {
                process.close();
            }
            glib::Propagation::Proceed
        });
    }

    fn row_id(&self, row: &gtk::ListBoxRow) -> Option<ItemRef> {
        if !self.accept_row_input.get() {
            return None;
        }
        self.rows.borrow().get(row.index() as usize).map(|row| row.id.clone())
    }

    fn search_changed(self: &Rc<Self>) {
        self.accept_row_input.set(false);
        self.ticket.take();
        self.preview.set_text("");
        self.copy.set_sensitive(false);
        self.pending.borrow_mut().clear();
        self.enqueue(Input::Search(self.search.text().to_string()));
    }

    fn enqueue(self: &Rc<Self>, input: Input) {
        self.pending.borrow_mut().push_back(input);
        self.next();
    }

    fn next(self: &Rc<Self>) {
        let Some(stream) = self.stream.take() else { return };
        loop {
            let Some(input) = self.pending.borrow_mut().pop_front() else {
                self.stream.set(Some(stream));
                return;
            };
            let turn = match input {
                Input::Search(query) => Turn::Search(query),
                Input::Move(step) => Turn::Move(step),
                Input::Highlight(item) => Turn::Highlight(item),
                Input::Copy => {
                    let Some(ticket) = self.ticket.take() else { continue };
                    Turn::Copy(ticket, glib::uuid_string_random().replace('-', ""))
                }
            };
            self.request(turn, stream);
            return;
        }
    }

    fn request(self: &Rc<Self>, turn: Turn, mut stream: Stream) {
        let submitted_query = self.search.text();
        let copying = matches!(turn, Turn::Copy(..));
        self.ticket.take();
        self.copy.set_sensitive(false);
        let picker = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let started = Instant::now();
            let reply = gio::spawn_blocking(move || {
                let reply = stream.turn(turn);
                (stream, reply)
            })
            .await;
            let Some(picker) = picker.upgrade().filter(|picker| !picker.closed.get()) else {
                return;
            };
            let Ok((mut stream, reply)) = reply else {
                picker.disconnected();
                return;
            };
            match reply {
                Ok(Reply::Copy(text)) => {
                    // The engine holds its checked delivery only through the ack deadline.
                    let copied = picker.search.text() == submitted_query
                        && started.elapsed() < Duration::from_millis(PASTE_DEADLINE_MS)
                        && !text.contains('\0')
                        && picker
                            .search
                            .clipboard()
                            .set_content(Some(&gdk::ContentProvider::for_value(&text.to_value())))
                            .is_ok();
                    let ack = gio::spawn_blocking(move || stream.acknowledge(copied).map(|()| stream)).await;
                    if picker.closed.get() {
                        return;
                    }
                    if copied {
                        picker.toast.add_toast(adw::Toast::new(&word("picker-copied")));
                        if picker.search.text() == submitted_query {
                            if submitted_query.is_empty() {
                                picker.search_changed();
                            } else {
                                picker.search.set_text("");
                            }
                            picker.search.grab_focus();
                        }
                    } else {
                        picker
                            .toast
                            .add_toast(adw::Toast::new(&word("picker-native-request-failed")));
                        if picker.search.text() == submitted_query {
                            picker.search_changed();
                        }
                    }
                    if let Ok(Ok(stream)) = ack {
                        picker.stream.set(Some(stream));
                        picker.next();
                    } else {
                        picker.disconnected();
                    }
                    return;
                }
                Ok(Reply::Opened(opened)) => {
                    if let Some(status) = opened.status.into_iter().next() {
                        picker.library_status.replace(status.text);
                    }
                    picker.present_reply(opened.state, stream);
                }
                Ok(Reply::State(state)) => picker.present_reply(state, stream),
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    picker.stream.set(Some(stream));
                    if picker.search.text() != submitted_query {
                        picker.next();
                    } else {
                        let id = if copying {
                            "picker-copy-error"
                        } else {
                            "picker-native-request-failed"
                        };
                        picker.status.set_text(&word(id));
                        picker.status.set_visible(true);
                    }
                }
                Err(_) => picker.disconnected(),
            }
        });
    }

    fn present_reply(self: &Rc<Self>, state: State, stream: Stream) {
        if self.search.text() != state.query {
            self.stream.set(Some(stream));
            self.next();
            return;
        }

        let rows: Vec<_> = state.sections.into_iter().flat_map(|section| section.rows).collect();
        let highlight = state.highlight.and_then(|id| rows.iter().position(|row| row.id == id));
        self.accept_row_input.set(false);
        if *self.rows.borrow() != rows {
            while let Some(child) = self.results.first_child() {
                self.results.remove(&child);
            }
            for row in &rows {
                self.results.append(&make_row(row));
            }
            self.rows.replace(rows);
        }
        let row = highlight.and_then(|index| self.results.row_at_index(index as i32));
        self.results.select_row(row.as_ref());
        self.accept_row_input.set(true);
        if let Some((bounds, adjustment)) = row
            .and_then(|row| row.compute_bounds(&self.results))
            .zip(self.results.adjustment())
        {
            adjustment.clamp_page(f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
        }

        let library_status = self.library_status.borrow();
        let status = if let Some(status) = state.status.first() {
            status.text.clone()
        } else if !library_status.is_empty() {
            library_status.clone()
        } else if self.rows.borrow().is_empty() {
            word(if state.query.is_empty() {
                "picker-type-to-find"
            } else {
                "picker-no-matches"
            })
        } else {
            String::new()
        };
        self.status.set_text(&status);
        self.status.set_visible(!status.is_empty());
        self.preview
            .set_text(state.preview.as_ref().map_or("", |preview| preview.text.as_str()));
        self.copy.set_sensitive(state.preview.is_some());
        self.ticket.replace(state.preview);
        self.stream.set(Some(stream));
        self.next();
    }

    fn disconnected(&self) {
        self.search.set_sensitive(false);
        self.status.set_text(&word("picker-native-engine-disconnected"));
        self.status.set_visible(true);
    }
}

fn make_row(row: &Row) -> gtk::Box {
    let title = row.title.clone().unwrap_or_else(|| word("picker-native-untitled"));
    let title = gtk::Label::builder().label(title).wrap(true).xalign(0.0).build();
    let byline = gtk::Label::builder()
        .label(&row.full_byline)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label"])
        .visible(!row.full_byline.is_empty())
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&title);
    content.append(&byline);
    content
}

fn set_search_mark(search: &gtk::Entry, dark: bool) {
    let artwork: &[u8] = if dark {
        include_bytes!("../../../brand/exports/png/ibis-mark-on-dark-512.png")
    } else {
        include_bytes!("../../../brand/exports/png/ibis-mark-512.png")
    };
    let bytes = glib::Bytes::from_static(artwork);
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    if let Ok(mark) = gtk::gdk_pixbuf::Pixbuf::from_stream_at_scale(&stream, 32, 32, true, gio::Cancellable::NONE) {
        let texture = gdk::Texture::for_pixbuf(&mark);
        search.set_icon_from_paintable(gtk::EntryIconPosition::Primary, Some(&texture));
    }
}
