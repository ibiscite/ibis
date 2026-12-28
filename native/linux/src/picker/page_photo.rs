//! Read only the photograph chosen in the file portal. Neither the photo
//! nor its words enter the picker query, library or daemon.
use super::*;
use gtk::gdk_pixbuf::PixbufLoader;
use ibis_core::printed_page;
use std::io::Read;

impl Picker {
    pub(super) fn read_page_photo(self: &Rc<Self>) {
        let Some(window) = self.search.root().and_downcast::<gtk::Window>() else {
            return;
        };
        if self.reading_screen.get() || self.outside.get() != 0 {
            return;
        }
        let outside = Outside::new(self);
        let opening = self.presentation.get();
        let picker = Rc::downgrade(self);
        settings::choose_named_file(
            &window,
            "picker-native-read-page-photo",
            &["jpg".into(), "jpeg".into(), "png".into()],
            None,
            move |choice| {
                let Some(picker) = picker
                    .upgrade()
                    .filter(|p| p.search.is_mapped() && p.presentation.get() == opening)
                else {
                    return;
                };
                let path = match choice {
                    settings::FileChoice::Selected(path) => path,
                    settings::FileChoice::Dismissed => return,
                    settings::FileChoice::Unavailable => {
                        return picker.set_status(&word("picker-native-photo-unreadable"));
                    }
                };
                picker.set_status(&word("picker-native-reading-screen-text"));
                glib::spawn_future_local(async move {
                    let read = read(path).await;
                    if !picker.search.is_mapped() || picker.presentation.get() != opening {
                        return;
                    }
                    match read {
                        Ok((image, text)) => {
                            picker.set_status("");
                            let dialog = review(&picker, &image, &text);
                            let guard = std::cell::Cell::new(Some(outside));
                            dialog.connect_closed(move |_| drop(guard.take()));
                            dialog.present(Some(&picker.search));
                        }
                        Err(id) => picker.set_status(&word(id)),
                    }
                });
            },
        );
    }
}

async fn read(path: String) -> Result<(gdk::Texture, String), &'static str> {
    const UNREADABLE: &str = "picker-native-photo-unreadable";
    let (image, bytes) = gio::spawn_blocking(move || decode(&path))
        .await
        .ok()
        .flatten()
        .ok_or(UNREADABLE)?;
    let text = screen_text::read_photo(&bytes, catalogue::language().tag())
        .await
        .map_err(|_| "picker-native-photo-reader")?
        .join("\n");
    if text.trim().is_empty() {
        return Err(UNREADABLE);
    }
    Ok((image, text))
}

/// Pin the decoder to a raster format and apply the camera orientation.
fn decode(path: &str) -> Option<(gdk::Texture, glib::Bytes)> {
    const LIMIT: u64 = 64 * 1024 * 1024;
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut data = Vec::new();
    if file.take(LIMIT + 1).read_to_end(&mut data).ok()? as u64 > LIMIT {
        return None;
    }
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
    let written = loader.write(&data);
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
    buffer.place_cursor(&buffer.start_iter());
    columns.append(&gtk::ScrolledWindow::builder().child(&editor).build());
    body.append(&columns);
    let copy = gtk::Button::with_label(&word("picker-native-photo-copy"));
    copy.add_css_class("suggested-action");
    body.append(&copy);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&body));
    let dialog = adw::Dialog::builder()
        .title(word("picker-native-read-page-photo"))
        .content_width(layout_tokens::PICKER_COMPACT_DESKTOP_WIDTH as i32)
        .content_height(layout_tokens::SETTINGS_HEIGHT as i32)
        .child(&view)
        .build();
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
            if picker.publish_copy(&gdk::ContentProvider::for_value(&quote.to_value())) {
                dialog.close();
            } else {
                hint.set_text(&word("picker-native-request-failed"));
            }
        }
    ));
    dialog
}
