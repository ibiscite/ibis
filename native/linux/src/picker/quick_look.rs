//! A single page in a sheet over the picker. Use the reader's resolved
//! attachment and renderer, even when several PDFs have the same name.
use super::*;
use ibis_engine::preview::contract::{PreviewOpenRequest, PreviewPageRequest, PreviewReply};

struct Look {
    client: preview_client::Client,
    item: ItemRef,
    files: Vec<PickerPdf>,
    choose: gtk::DropDown,
    page: gtk::SpinButton,
    position: gtk::Label,
    picture: gtk::Picture,
    problem: gtk::Label,
    spinner: adw::Spinner,
    stack: gtk::Stack,
    doc: Cell<Option<u64>>,
    revision: Cell<u64>,
}

impl Picker {
    pub(super) fn close_quick_look(&self) {
        if let Some(sheet) = self.quick_look.upgrade() {
            sheet.force_close();
            self.quick_look.set(None);
        }
    }

    pub(super) fn quick_look(self: &Rc<Self>, title: &str, item: &ItemRef, files: &[PickerPdf]) -> bool {
        let names: Option<Vec<_>> = files
            .iter()
            .map(|file| {
                gio::File::for_uri(&file.uri)
                    .basename()?
                    .into_os_string()
                    .into_string()
                    .ok()
            })
            .collect();
        let Some(names) = names.filter(|names| !names.is_empty()) else {
            return false;
        };
        self.close_quick_look();
        let choose = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        choose.update_property(&[gtk::accessible::Property::Label(title)]);
        let header = adw::HeaderBar::new();
        if files.len() > 1 {
            header.set_title_widget(Some(&choose));
        }
        let read = gtk::Button::builder().label(word("picker-attachment-read")).build();
        header.pack_start(&read);
        let page = gtk::SpinButton::with_range(1., 1., 1.);
        page.set_numeric(true);
        page.update_property(&[gtk::accessible::Property::Label(&word("reader-page-in-view"))]);
        let position = gtk::Label::new(None);
        let controls = bar();
        controls.append(&page);
        controls.append(&position);
        let footer = gtk::ActionBar::new();
        footer.set_center_widget(Some(&controls));
        let stack = gtk::Stack::new();
        let picture = gtk::Picture::builder().can_shrink(true).build();
        let spinner = adw::Spinner::builder()
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        let problem = gtk::Label::builder().wrap(true).build();
        stack.add_child(&spinner);
        stack.add_child(&picture);
        stack.add_child(&problem);
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.set_content(Some(&stack));
        view.add_bottom_bar(&footer);
        let sheet = adw::Dialog::builder()
            .title(title)
            .content_width(640)
            .content_height(720)
            .child(&view)
            .build();
        let look = Rc::new(Look {
            client: self.preview_client(),
            item: item.clone(),
            files: files.to_vec(),
            choose,
            page,
            position,
            picture,
            problem,
            spinner,
            stack,
            doc: Cell::default(),
            revision: Cell::default(),
        });
        let weak = Rc::downgrade(&look);
        look.choose.connect_selected_notify(move |_| {
            if let Some(look) = weak.upgrade() {
                look.open();
            }
        });
        let weak = Rc::downgrade(&look);
        look.page.connect_value_changed(move |page| {
            if page.is_sensitive()
                && let Some(look) = weak.upgrade()
            {
                look.draw();
            }
        });
        read.connect_clicked(glib::clone!(
            #[weak(rename_to = picker)]
            self,
            #[weak]
            look,
            #[weak]
            sheet,
            move |_| {
                let Some(file) = look.files.get(look.choose.selected() as usize) else {
                    return;
                };
                let attachment = file.attachment.clone();
                sheet.close();
                glib::spawn_future_local(async move {
                    picker
                        .open_preview(&look.item, Some(attachment), Default::default())
                        .await;
                });
            }
        ));
        look.open();
        sheet.connect_closed(move |_| look.close());
        self.quick_look.set(Some(&sheet));
        sheet.present(Some(&self.search));
        true
    }
}

impl Look {
    fn close(&self) {
        self.revision.set(self.revision.get() + 1);
        if let Some(doc) = self.doc.take() {
            let client = self.client.clone();
            glib::spawn_future_local(async move { client.close(doc).await });
        }
    }

    fn open(self: &Rc<Self>) {
        self.close();
        self.page.set_sensitive(false);
        self.page.set_value(1.);
        self.position.set_text("");
        self.stack.set_visible_child(&self.spinner);
        let Some(file) = self.files.get(self.choose.selected() as usize) else {
            return;
        };
        let request = PreviewOpenRequest {
            target: preview_client::item_target(&self.item, Some(file.attachment.clone())),
            library_file: None,
            printed: None,
            words: None,
            peek: None,
            handoff: None,
        };
        let revision = self.revision.get();
        let look = self.clone();
        glib::spawn_future_local(async move {
            let current = || look.revision.get() == revision;
            // A late open still owns a document and has to release it.
            let reply = look.client.request_preview_open(&request, || true).await;
            match reply {
                Ok(PreviewReply::Open { value }) if current() => {
                    look.doc.set(Some(value.doc));
                    look.page.set_range(1., f64::from(value.pages));
                    look.page.set_sensitive(value.pages > 1);
                    look.draw();
                }
                Ok(PreviewReply::Open { value }) => look.client.close(value.doc).await,
                other if current() => {
                    let message = match other {
                        Ok(PreviewReply::Failure { message, .. }) => message,
                        _ => word("picker-native-request-failed"),
                    };
                    look.problem.set_text(&message);
                    look.stack.set_visible_child(&look.problem);
                }
                _ => {}
            }
        });
    }

    fn draw(self: &Rc<Self>) {
        let Some(doc) = self.doc.get() else { return };
        let page = self.page.value_as_int() as u32;
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        let label = word_with(
            "reader-page-of",
            &[
                ("index", &page.to_string()),
                ("count", &self.page.adjustment().upper().to_string()),
            ],
        );
        self.position.set_text(&label);
        self.stack.set_visible_child(&self.spinner);
        let look = self.clone();
        glib::spawn_future_local(async move {
            let current = || look.revision.get() == revision;
            let texture = render(&look.client, doc, page, current).await;
            if current() {
                if let Some(texture) = texture {
                    look.picture.set_alternative_text(Some(&label));
                    look.picture.set_paintable(Some(&texture));
                    look.stack.set_visible_child(&look.picture);
                } else {
                    look.problem
                        .set_text(&word_with("reader-page-unavailable", &[("index", &page.to_string())]));
                    look.stack.set_visible_child(&look.problem);
                }
            }
        });
    }
}

async fn render(
    client: &preview_client::Client,
    doc: u64,
    page: u32,
    current: impl Fn() -> bool,
) -> Option<gdk::MemoryTexture> {
    let PreviewReply::Page { value } = client
        .request_preview_page(&PreviewPageRequest { doc, page }, &current)
        .await
        .ok()?
    else {
        return None;
    };
    preview_window::page_texture(client, doc, &value, 1600, false, current).await
}
