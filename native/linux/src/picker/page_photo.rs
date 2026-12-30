//! The photo and copied screenshot use the same bounded raster decoder and
//! local OCR. Only screenshot text goes to the engine for a search.
use super::*;
use gtk::gdk_pixbuf::PixbufLoader;
use ibis_core::printed_page;
use std::io::Read;

const LIMIT: u64 = 64 * 1024 * 1024;

impl Picker {
    pub(super) async fn copied_screenshot(&self, window: &gtk::Window, guard: Option<u64>) -> PickerOutcome {
        let opening = self.opening.get();
        let current = || {
            guard == Some(self.clipboard_changes.get())
                && !self.closed.get()
                && window.is_active()
                && self.opening.get() == opening
        };
        if !current() {
            return PickerOutcome::Failed {};
        }
        let Ok((stream, _)) = self
            .search
            .clipboard()
            .read_future(&["image/png", "image/jpeg"], glib::Priority::DEFAULT)
            .await
        else {
            return PickerOutcome::Failed {};
        };
        let mut data = Vec::new();
        while current() {
            let Ok(chunk) = stream.read_bytes_future(65536, glib::Priority::DEFAULT).await else {
                return PickerOutcome::Failed {};
            };
            if chunk.is_empty() {
                break;
            }
            if data.len() + chunk.len() > LIMIT as usize {
                return PickerOutcome::Failed {};
            }
            data.extend_from_slice(&chunk);
        }
        if !current() {
            return PickerOutcome::Failed {};
        }
        let Ok(Some((_, bytes))) = gio::spawn_blocking(move || raster(&data)).await else {
            return PickerOutcome::Failed {};
        };
        if !current() {
            return PickerOutcome::Failed {};
        }
        match crate::screen_text::read_photo(&bytes, catalogue::language().tag()).await {
            _ if !current() => PickerOutcome::Failed {},
            Ok(lines) => PickerOutcome::Text { text: lines.join("\n") },
            Err(_) => PickerOutcome::NoReader {},
        }
    }

    pub(super) async fn read_page_photo(self: &Rc<Self>, window: &gtk::Window) -> PickerOutcome {
        let _outside = Outside::new(self);
        let opening = self.opening.get();
        let current = || self.opening.get() == opening && !self.closed.get() && window.is_visible();
        let filter = settings::files_named(&["jpg", "jpeg", "png"]);
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .filters(&filters)
            .title(word("picker-native-read-page-photo"))
            .default_filter(&filter)
            .build();
        let path = match dialog.open_future(Some(window)).await {
            Err(error) if crate::dismissed(&error) => return PickerOutcome::Done {},
            Ok(file) if current() => crate::local_path(file),
            _ => None,
        };
        let Some(path) = path else {
            return PickerOutcome::Failed {};
        };
        let Ok(Some((image, bytes))) = gio::spawn_blocking(move || decode(&path)).await else {
            return PickerOutcome::Failed {};
        };
        let Ok(lines) = crate::screen_text::read_photo(&bytes, catalogue::language().tag()).await else {
            return PickerOutcome::NoReader {};
        };
        if lines.is_empty() {
            return PickerOutcome::Failed {};
        }
        if current() {
            review(self, &image, &lines.join("\n")).present(Some(&self.search));
        }
        PickerOutcome::Done {}
    }
}

/// Pin the decoder to a raster format and apply the camera orientation.
fn decode(path: &str) -> Option<(gdk::Texture, glib::Bytes)> {
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut data = Vec::new();
    if file.take(LIMIT + 1).read_to_end(&mut data).ok()? as u64 > LIMIT {
        return None;
    }
    raster(&data)
}

fn raster(data: &[u8]) -> Option<(gdk::Texture, glib::Bytes)> {
    let format = if data.starts_with(b"\xff\xd8") { "jpeg" } else { "png" };
    let loader = PixbufLoader::with_type(format).ok()?;
    loader.connect_size_prepared(|loader, width, height| {
        if i64::from(width) * i64::from(height) > 64_000_000 {
            loader.set_size(1, 1);
        } else if width.max(height) > 4096 {
            let scale = |n: i32| (i64::from(n) * 4096 / i64::from(width.max(height))).max(1) as i32;
            loader.set_size(scale(width), scale(height));
        }
    });
    let written = loader.write(data);
    loader.close().ok()?;
    written.ok()?;
    let image = loader.pixbuf()?.apply_embedded_orientation()?;
    if image.width() < 2 || image.height() < 2 {
        return None;
    }
    let bytes = glib::Bytes::from_owned(image.save_to_bufferv("png", &[]).ok()?);
    Some((gdk::Texture::from_bytes(&bytes).ok()?, bytes))
}

fn review(picker: &Rc<Picker>, image: &gdk::Texture, text: &str) -> adw::Dialog {
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(design::GAP_GROUP)
        .margin_start(design::GAP_SECTION)
        .margin_end(design::GAP_SECTION)
        .margin_bottom(design::GAP_SECTION)
        .build();
    let hint = gtk::Label::new(Some(&word("picker-native-photo-check")));
    hint.set_wrap(true);
    body.append(&hint);
    let page = adw::EntryRow::builder().title(word("picker-native-photo-page")).build();
    page.set_text(printed_page::suggestion(text).unwrap_or_default());
    crate::forms::watch(&page);
    let list = gtk::ListBox::new();
    list.add_css_class("boxed-list");
    list.append(&page);
    body.append(&list);

    let columns = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
    columns.set_homogeneous(true);
    columns.set_vexpand(true);
    let picture = gtk::Picture::for_paintable(image);
    let photo = gtk::ScrolledWindow::builder().child(&picture).build();
    let zoom = gtk::GestureClick::new();
    zoom.connect_released(glib::clone!(
        #[weak]
        picture,
        move |_, _, _, _| picture.set_can_shrink(!picture.can_shrink())
    ));
    picture.add_controller(zoom);
    columns.append(&photo);
    let editor = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).build();
    editor.update_property(&[gtk::accessible::Property::Label(&hint.text())]);
    // A selection in this private draft must not be published to PRIMARY
    // or cleared when the person selects the page number. Balance GTK's
    // own realize/unrealize pair for each appearance of the view.
    editor.connect_realize(|view| view.buffer().remove_selection_clipboard(&view.primary_clipboard()));
    editor.connect_unrealize(|view| view.buffer().add_selection_clipboard(&view.primary_clipboard()));
    let buffer = editor.buffer();
    buffer.set_text(text);
    crate::forms::watch_text(&editor);
    buffer.place_cursor(&buffer.start_iter());
    columns.append(&gtk::ScrolledWindow::builder().child(&editor).build());
    body.append(&columns);
    let copy = gtk::Button::with_label(&word("picker-native-photo-copy"));
    copy.add_css_class("suggested-action");
    body.append(&copy);
    let view = adw::ToolbarView::new();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let cancel = gtk::Button::with_label(&word("home-cancel"));
    header.pack_start(&cancel);
    view.add_top_bar(&header);
    view.set_content(Some(&body));
    let dialog = adw::Dialog::builder()
        .title(word("picker-native-read-page-photo"))
        .content_width(layout_tokens::PICKER_COMPACT_DESKTOP_WIDTH as i32)
        .content_height(layout_tokens::SETTINGS_HEIGHT as i32)
        .child(&view)
        .build();
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| crate::forms::cancel(&dialog)
    ));
    copy.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[weak]
        picker,
        move |_| {
            let quote = buffer.selection_bounds().and_then(|(start, end)| {
                printed_page::quotation(
                    &buffer.text(&start, &end, false),
                    &page.text(),
                    &word("picker-native-photo-prefix"),
                )
            });
            let Some(quote) = quote else {
                hint.set_text(&word("picker-native-photo-invalid"));
                return;
            };
            let provider = gdk::ContentProvider::for_value(&quote.to_value());
            if let Some(_write) = picker.delivery.clipboard.write.try_lock()
                && picker.publish_copy(&provider, picker.clipboard_changes.get())
            {
                dialog.force_close();
            } else {
                hint.set_text(&word("picker-native-request-failed"));
            }
        }
    ));
    dialog
}
