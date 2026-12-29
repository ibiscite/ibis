use super::*;
use ibis_core::contract::home::{
    HomeShare, HomeShareAs, HomeShareChoice, HomeShareFile, HomeShareMain, HomeShareWords, HomeSendOffer,
};

/// The Share sheet: what is shared, as what, how it will look, and one main button. Every choice
/// asks the engine again, and what the buttons hand over is the rendering the preview shows.
pub(super) struct Sheet {
    dialog: adw::Dialog,
    source: HomePackSource,
    choice: RefCell<HomeShareChoice>,
    share: RefCell<Option<HomeShare>>,
    /// A choice made while the last one was still being prepared.
    again: Cell<bool>,
    preparing: Cell<bool>,
    /// The rows are being filled in, not chosen.
    filling: Cell<bool>,
    cancel: gtk::Button,
    main: gtk::Button,
    options: adw::PreferencesGroup,
    way: adw::ComboRow,
    style: adw::ComboRow,
    styles: Vec<String>,
    format: adw::ComboRow,
    /// Folder, numbered, PDFs and reference files, for a pack.
    switches: [adw::SwitchRow; 4],
    preview: gtk::Box,
    left_out: gtk::Box,
    withheld: gtk::Box,
    proceed: gtk::Button,
    problem: gtk::Label,
    offers: gtk::Box,
    copy: gtk::Button,
    save: gtk::MenuButton,
    open: gtk::Button,
    spinner: adw::Spinner,
    waiting: Rc<Cell<bool>>,
    /// Changes as soon as a new preview is requested.
    revision: Cell<u64>,
    /// A file is being checked or handed over.
    saving: Cell<bool>,
    bar: gtk::ActionBar,
    /// Why there is nothing to share at all.
    nothing: adw::StatusPage,
    words: HomeShareWords,
}

/// Only the sheet and choice that asked for a file can hand it over.
struct Selection {
    sheet: std::rc::Weak<Sheet>,
    revision: u64,
    generation: u64,
}

impl Selection {
    fn current(&self, home: &Home) -> Option<Rc<Sheet>> {
        home.sheet.borrow().clone().filter(|sheet| {
            home.generation.get() == self.generation
                && sheet.revision.get() == self.revision
                && self.sheet.ptr_eq(&Rc::downgrade(sheet))
        })
    }

    fn begin(&self, home: &Home) -> bool {
        self.current(home).is_some_and(|sheet| !sheet.saving.replace(true))
    }

    async fn validate(&self, home: &Rc<Home>, library: Option<String>, path: &str) -> bool {
        let path = path.to_owned();
        let problem = home
            .call(move |stream| stream.home_save_share(library, path, None, false))
            .await
            .unwrap_or_else(|_| Some(word("picker-native-request-failed")));
        let Some(sheet) = self.current(home) else { return false };
        if let Some(problem) = problem {
            sheet.saving.set(false);
            sheet.fail(&problem);
            return false;
        }
        true
    }
}

/// Four lines; more of them scroll.
const LEFT_OUT_HEIGHT: i32 = 96;

impl Home {
    pub(super) fn dismiss_library_share(&self) {
        let sheet = self.sheet.borrow().clone();
        if let Some(sheet) = sheet
            && matches!(
                sheet.source,
                HomePackSource::Shown { .. } | HomePackSource::Selection { .. }
            )
        {
            self.sheet.take();
            sheet.dialog.force_close();
        }
    }

    pub(super) fn show_pending_share(self: &Rc<Self>) {
        if self.busy.get() || self.model.borrow().is_none() {
            return;
        }
        if let Some(source) = self.pending_share.take() {
            self.share_sheet(source, None);
        } else if self.sheet.borrow().as_ref().is_some_and(|sheet| sheet.again.take()) {
            self.prepare_share();
        }
    }

    pub(super) fn share_sheet(self: &Rc<Self>, source: HomePackSource, current_style: Option<HomeSection>) {
        let sheet = {
            let model = self.model.borrow();
            let Some(model) = model.as_ref() else { return };
            let style = current_style.and_then(|section| self.styles.borrow()[slot(section)].clone());
            Rc::new(Sheet::new(model, source, style))
        };
        if let Some(old) = self.sheet.replace(Some(sheet.clone())) {
            old.dialog.force_close();
        }
        for row in [&sheet.way, &sheet.style, &sheet.format] {
            let home = Rc::downgrade(self);
            row.connect_selected_notify(move |_| {
                if let Some(home) = home.upgrade() {
                    home.share_chosen();
                }
            });
        }
        for row in &sheet.switches {
            let home = Rc::downgrade(self);
            row.connect_active_notify(move |_| {
                if let Some(home) = home.upgrade() {
                    home.share_chosen();
                }
            });
        }
        let dialog = sheet.dialog.downgrade();
        sheet.cancel.connect_clicked(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        });
        self.on_click(&sheet.main, |home| {
            match home.shared(|share| matches!(share.main, HomeShareMain::Copy)) {
                Some(true) => home.copy_share(),
                Some(false) => home.save_share(0),
                None => {}
            }
        });
        self.on_click(&sheet.copy, |home| home.copy_share());
        self.on_click(&sheet.open, |home| home.open_share());
        self.on_click(&sheet.proceed, |home| {
            let Some(sheet) = home.sheet.borrow().clone() else {
                return;
            };
            let revision = sheet.share.borrow().as_ref().and_then(|share| share.acknowledge);
            if let Some(revision) = revision.filter(|_| !home.busy.get()) {
                sheet.way.grab_focus();
                sheet.wait(true);
                sheet.preparing.set(true);
                home.run(HomeWork::AcknowledgeShare { revision });
            }
        });
        let home = Rc::downgrade(self);
        sheet.dialog.connect_closed(move |dialog| {
            if let Some(home) = home.upgrade()
                && home
                    .sheet
                    .borrow()
                    .as_ref()
                    .is_some_and(|sheet| &sheet.dialog == dialog)
                && let Some(sheet) = home.sheet.take()
                && sheet.preparing.get()
                && let Some(cancel) = home.cancel_job.take()
            {
                let _ = cancel.send(());
            }
        });
        sheet.dialog.present(Some(&self.window));
        self.prepare_share();
    }

    fn shared<T>(&self, read: impl FnOnce(&HomeShare) -> T) -> Option<T> {
        let sheet = self.sheet.borrow();
        let share = sheet.as_ref()?.share.borrow();
        share.as_ref().filter(|share| share.handoff.is_some()).map(read)
    }

    fn share_chosen(self: &Rc<Self>) {
        let Some(sheet) = self.sheet.borrow().clone() else {
            return;
        };
        if sheet.filling.get() {
            return;
        }
        sheet.read();
        self.prepare_share();
    }

    fn prepare_share(self: &Rc<Self>) {
        let Some(sheet) = self.sheet.borrow().clone() else {
            return;
        };
        sheet.wait(true);
        if self.busy.get() {
            sheet.again.set(true);
            if sheet.preparing.get()
                && let Some(cancel) = self.cancel_job.take()
            {
                let _ = cancel.send(());
            }
            return;
        }
        sheet.preparing.set(true);
        self.run(HomeWork::PrepareShare {
            source: sheet.source.clone(),
            choice: sheet.choice.borrow().clone(),
        });
    }

    /// The answer to `PrepareShare` or `AcknowledgeShare`, or why there is none.
    pub(super) fn share_ready(self: &Rc<Self>, answer: Result<HomeShare, String>, destination: HomeSection) {
        let sheet = self.sheet.borrow().clone();
        if let Some(sheet) = &sheet {
            sheet.preparing.set(false);
            if !sheet.again.get() {
                let first = sheet.share.borrow().is_none();
                sheet.wait(false);
                match answer {
                    Ok(share) => {
                        self.fill_share(sheet, share);
                        // Return shares what the sheet opened with. A pressed
                        // button that went away must not take the keyboard along.
                        if first || sheet.dialog.focus().is_none() {
                            sheet.main.grab_focus();
                        }
                    }
                    Err(message) => {
                        // What the preview shows is not what was asked for now.
                        sheet.hold();
                        sheet.fail(&message);
                    }
                }
            }
        }
        self.end(destination);
    }

    fn fill_share(self: &Rc<Self>, sheet: &Rc<Sheet>, share: HomeShare) {
        sheet.fill(&share);
        // What waits for a yes is said above the buttons; what had one, below the preview.
        for part in [&sheet.left_out, &sheet.withheld] {
            clear(part);
            part.set_visible(false);
        }
        let lines = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        for line in &share.exclusions {
            lines.append(&label(line));
        }
        if !share.exclusions.is_empty() && share.acknowledge.is_none() {
            sheet.left_out.append(&lines);
            sheet.left_out.set_visible(true);
        } else if !share.exclusions.is_empty() {
            sheet.withheld.append(
                &gtk::ScrolledWindow::builder()
                    .hscrollbar_policy(gtk::PolicyType::Never)
                    .propagate_natural_height(true)
                    .max_content_height(LEFT_OUT_HEIGHT)
                    .child(&lines)
                    .build(),
            );
            sheet.withheld.set_visible(true);
        }
        sheet.proceed.set_visible(share.acknowledge.is_some());
        let files = share.handoff.as_ref().map_or(&[][..], |handoff| &handoff.files);
        let actions = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        for (index, file) in files.iter().enumerate() {
            self.action(
                &actions,
                &format!("save{index}"),
                Box::new(move |home: &Rc<Home>| home.save_share(index)),
            );
            menu.append(Some(&file.label), Some(&format!("refs.save{index}")));
        }
        sheet.save.insert_action_group("refs", Some(&actions));
        sheet.save.set_menu_model(Some(&menu));
        clear(&sheet.offers);
        for offer in share.handoff.iter().flat_map(|handoff| &handoff.sends) {
            self.send_offer(&sheet.offers, offer);
        }
        sheet.share.replace(Some(share));
    }

    fn send_offer(self: &Rc<Self>, offers: &gtk::Box, offer: &HomeSendOffer) {
        let review = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_RELATED);
        review.append(&label(&offer.review));
        if let Some(confirmation) = offer.confirmation.clone() {
            let send = button(&offer.label, false);
            let group = offers.downgrade();
            let unknown = offer.unknown.clone();
            self.on_click(&send, move |home| {
                if !home.busy.get()
                    && let Some(group) = group.upgrade()
                    && group.is_visible()
                {
                    // One confirmation is sent once. The staged file stays for Save As and Open With.
                    group.set_visible(false);
                    home.unknown.replace(unknown.clone());
                    home.run(HomeWork::Send {
                        confirmation: confirmation.clone(),
                    });
                }
            });
            review.append(&send);
        }
        offers.append(
            &gtk::Expander::builder()
                .label(&offer.destination)
                .child(&review)
                .build(),
        );
    }

    pub(super) fn send_result(&self, words: &HomeWords, message: &str, link: Option<&str>) {
        let dialog = adw::AlertDialog::new(Some(&words.share_pack), Some(message));
        dialog.add_response("close", &words.cancel);
        if let Some(link) = link {
            dialog.set_extra_child(Some(&gtk::LinkButton::with_label(link, &words.open_sent)));
        }
        dialog.present(Some(&self.window));
    }

    fn copy_share(self: &Rc<Self>) {
        let content = self.shared(|share| {
            let handoff = share.handoff.as_ref()?;
            let text = handoff.text.as_deref()?;
            Some(crate::citation_content(
                text,
                handoff.html.as_deref(),
                handoff.rtf.as_deref(),
            ))
        });
        let Some(content) = content.flatten() else { return };
        if self.window.clipboard().set_content(Some(&content)).is_ok() {
            let copied = self
                .model
                .borrow()
                .as_ref()
                .map(|model| model.share.words.copied.clone());
            self.close_share();
            self.say(&copied.unwrap_or_default(), None);
        } else {
            self.share_failed();
        }
    }

    fn close_share(&self) {
        let sheet = self.sheet.borrow().clone();
        if let Some(sheet) = sheet {
            sheet.dialog.close();
        }
    }

    fn share_failed(&self) {
        if let Some(sheet) = self.sheet.borrow().as_ref() {
            sheet.fail(&word("picker-native-request-failed"));
        }
    }

    fn share_file(&self, index: usize) -> Option<(HomeShareFile, Selection)> {
        let sheet = self.sheet.borrow();
        let sheet = sheet.as_ref()?;
        if sheet.saving.get() || sheet.waiting.get() {
            return None;
        }
        let share = sheet.share.borrow();
        let file = share.as_ref()?.handoff.as_ref()?.files.get(index)?.clone();
        let selection = Selection {
            sheet: Rc::downgrade(sheet),
            revision: sheet.revision.get(),
            generation: self.generation.get(),
        };
        Some((file, selection))
    }

    fn open_share(self: &Rc<Self>) {
        let Some((file, selection)) = self.share_file(0) else {
            return;
        };
        let library = self.library_file.borrow().clone();
        let home = self.clone();
        glib::spawn_future_local(async move {
            if !selection.begin(&home) || !selection.validate(&home, library, &file.path).await {
                return;
            }
            let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(&file.path)));
            launcher.set_always_ask(true);
            let result = launcher.launch_future(Some(&home.window)).await;
            let Some(sheet) = selection.current(&home) else { return };
            sheet.saving.set(false);
            match result {
                Ok(()) => {
                    sheet.dialog.close();
                }
                Err(problem) if !crate::dismissed(&problem) => {
                    sheet.fail(&word("picker-native-request-failed"));
                }
                Err(_) => {}
            }
        });
    }

    fn save_share(self: &Rc<Self>, index: usize) {
        let Some((HomeShareFile { filename, path, .. }, selection)) = self.share_file(index) else {
            return;
        };
        let folder = std::path::Path::new(&path).is_dir();
        // Kept from the sheet's own opening, so that a later change never saves over a library.
        let library = self.library_file.borrow().clone();
        let dialog = gtk::FileDialog::builder().initial_name(&filename).modal(true).build();
        let home = Rc::downgrade(self);
        let save = move |chosen: Result<gio::File, glib::Error>| {
            let Some(home) = home.upgrade() else { return };
            let Some(sheet) = selection.current(&home) else { return };
            let destination = match chosen {
                Ok(destination) if folder => destination.child(&filename),
                Ok(destination) => destination,
                Err(problem) => {
                    if !crate::dismissed(&problem) {
                        sheet.fail(&word("picker-native-request-failed"));
                    }
                    return;
                }
            };
            glib::spawn_future_local(async move {
                if !selection.begin(&home) {
                    return;
                }
                let failed = || Some(word("picker-native-request-failed"));
                let problem = if folder {
                    if !selection.validate(&home, library, &path).await {
                        return;
                    }
                    let (source, to) = (gio::File::for_path(&path), destination.clone());
                    let copied = gio::spawn_blocking(move || copy_pack(&source, &to)).await;
                    if matches!(copied, Ok(Ok(()))) { None } else { failed() }
                } else if let Some(to) = crate::local_path(destination.clone()) {
                    // The system asked before it gave the name of a file that is there.
                    let replace = std::path::Path::new(&to).exists();
                    home.call(move |stream| stream.home_save_share(library, path, Some(to), replace))
                        .await
                        .unwrap_or_else(|_| failed())
                } else {
                    failed()
                };
                // The sheet this came from, which may be gone, and another open.
                if let Some(sheet) = selection.current(&home) {
                    sheet.saving.set(false);
                    match &problem {
                        None => {
                            sheet.dialog.close();
                        }
                        Some(problem) => return sheet.fail(problem),
                    }
                }
                if let Some(problem) = problem {
                    return home.say(&problem, None);
                }
                let shown = home.words(|words| words.reveal_file.clone());
                let offer = destination
                    .path()
                    .and_then(|path| path.into_os_string().into_string().ok())
                    .zip(shown.as_deref())
                    .map(|(path, label)| {
                        let run: Run = Box::new(move |home| home.reveal(&path));
                        (label, run)
                    });
                home.say(&word("home-exported"), offer);
            });
        };
        if folder {
            dialog.select_folder(Some(&self.window), gio::Cancellable::NONE, save);
        } else {
            dialog.save(Some(&self.window), gio::Cancellable::NONE, save);
        }
    }
}

impl Sheet {
    fn new(model: &HomeModel, source: HomePackSource, style: Option<String>) -> Self {
        let words = &model.share.words;
        let combo = |title: &str| adw::ComboRow::builder().title(title).visible(false).build();
        let way = combo(&words.as_label);
        let format = combo(&words.file_format);
        let names: Vec<_> = model.styles.iter().map(|style| style.label.as_str()).collect();
        let style_row = combo(&words.style);
        // Searching compares with the row's own text.
        style_row.set_expression(Some(&gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            None::<&gtk::Expression>,
            "string",
        )));
        style_row.set_enable_search(true);
        style_row.set_model(Some(&gtk::StringList::new(&names)));
        let options = adw::PreferencesGroup::new();
        for row in [&way, &style_row, &format] {
            options.add(row);
        }
        let switches = [&words.folder, &words.numbered, &words.pdfs, &words.reference_files].map(|title| {
            let row = adw::SwitchRow::builder().title(title).visible(false).build();
            options.add(&row);
            row
        });
        let column = |gap| gtk::Box::new(gtk::Orientation::Vertical, gap);
        let page = column(design::GAP_SECTION);
        page.set_margin_top(design::GAP_GROUP);
        page.set_margin_bottom(design::GAP_SECTION);
        page.set_margin_start(design::GAP_SECTION);
        page.set_margin_end(design::GAP_SECTION);
        let preview = column(design::GAP_RELATED);
        let left_out = column(design::GAP_RELATED);
        left_out.set_visible(false);
        let offers = column(design::GAP_RELATED);
        let problem = label("");
        problem.add_css_class("error");
        problem.set_visible(false);
        for part in [
            options.upcast_ref::<gtk::Widget>(),
            preview.upcast_ref(),
            left_out.upcast_ref(),
            offers.upcast_ref(),
        ] {
            page.append(part);
        }
        let nothing = adw::StatusPage::builder()
            .icon_name("document-send-symbolic")
            .css_classes(["compact"])
            .vexpand(true)
            .visible(false)
            .build();
        page.append(&nothing);
        // Above the buttons, so what holds them back is always in view.
        let notes = column(design::GAP_RELATED);
        let withheld = column(design::GAP_RELATED);
        withheld.set_visible(false);
        notes.append(&withheld);
        notes.append(&problem);
        notes.set_margin_top(design::GAP_RELATED);
        notes.set_margin_start(design::GAP_SECTION);
        notes.set_margin_end(design::GAP_SECTION);
        let cancel = gtk::Button::with_label(&words.cancel);
        let main = button(&words.copy, true);
        let header = adw::HeaderBar::builder()
            .show_start_title_buttons(false)
            .show_end_title_buttons(false)
            .build();
        header.pack_start(&cancel);
        header.pack_end(&main);
        let copy = gtk::Button::with_label(&words.copy);
        let save = gtk::MenuButton::builder()
            .label(&words.save_as)
            .css_classes(["raised"])
            .build();
        let open = gtk::Button::with_label(&words.open_with);
        let spinner = adw::Spinner::new();
        spinner.set_visible(false);
        let bar = gtk::ActionBar::new();
        bar.pack_start(&copy);
        bar.pack_start(&save);
        bar.pack_start(&open);
        let proceed = gtk::Button::with_label(&words.continue_without);
        proceed.set_visible(false);
        bar.pack_end(&proceed);
        bar.pack_end(&spinner);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.add_bottom_bar(&notes);
        toolbar.add_bottom_bar(&bar);
        toolbar.set_content(Some(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .child(&page)
                .build(),
        ));
        let dialog = adw::Dialog::builder()
            .title(&words.title)
            .content_width(520)
            .content_height(600)
            .child(&toolbar)
            .default_widget(&main)
            .build();
        let sheet = Self {
            dialog,
            source,
            choice: RefCell::new(HomeShareChoice {
                style,
                ..Default::default()
            }),
            share: RefCell::default(),
            again: Cell::default(),
            revision: Cell::default(),
            saving: Cell::default(),
            preparing: Cell::default(),
            filling: Cell::default(),
            cancel,
            main,
            options,
            way,
            style: style_row,
            styles: model.styles.iter().map(|style| style.id.clone()).collect(),
            format,
            switches,
            preview,
            left_out,
            withheld,
            proceed,
            problem,
            offers,
            copy,
            save,
            open,
            spinner,
            waiting: Rc::default(),
            bar,
            nothing,
            words: words.clone(),
        };
        sheet.wait(true);
        sheet
    }

    /// What the rows say now. A row that is not shown keeps what was chosen before.
    fn read(&self) {
        let share = self.share.borrow();
        let Some(share) = share.as_ref() else { return };
        let mut choice = self.choice.borrow_mut();
        choice.way = share.ways.get(self.way.selected() as usize).map(|way| way.way);
        if share.has_style
            && let Some(style) = self.styles.get(self.style.selected() as usize)
        {
            choice.style = Some(style.clone());
        }
        if let Some(format) = share.formats.get(self.format.selected() as usize) {
            choice.format = Some(format.format);
        }
        if self.switches[0].is_visible() {
            let [folder, numbered, pdfs, files] = &self.switches;
            choice.folder = folder.is_active();
            choice.numbered = numbered.is_active();
            choice.pdfs = pdfs.is_active();
            choice.reference_files = files.is_active();
        }
    }

    /// Nothing goes out while the preview shows an earlier choice.
    fn wait(&self, waiting: bool) {
        if waiting {
            self.revision.set(self.revision.get() + 1);
            self.saving.set(false);
        }
        for part in [
            self.main.upcast_ref::<gtk::Widget>(),
            self.copy.upcast_ref(),
            self.save.upcast_ref(),
            self.open.upcast_ref(),
            self.proceed.upcast_ref(),
            self.offers.upcast_ref(),
        ] {
            part.set_sensitive(!waiting);
        }
        if !waiting {
            self.spinner.set_visible(false);
        } else if !self.waiting.get() {
            let (spinner, still) = (self.spinner.downgrade(), self.waiting.clone());
            glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                if let Some(spinner) = spinner.upgrade() {
                    spinner.set_visible(still.get());
                }
            });
        }
        self.waiting.set(waiting);
    }

    fn fail(&self, message: &str) {
        let nothing = self.share.borrow().is_none();
        self.options.set_visible(!nothing);
        self.bar.set_visible(!nothing);
        self.nothing.set_visible(nothing);
        self.nothing.set_description(Some(&glib::markup_escape_text(message)));
        self.problem.set_label(message);
        self.problem.set_visible(!nothing);
        self.withheld.set_visible(false);
        self.proceed.set_visible(false);
        self.problem
            .announce(message, gtk::AccessibleAnnouncementPriority::Medium);
    }

    fn fill(&self, share: &HomeShare) {
        self.filling.set(true);
        self.problem.set_visible(false);
        self.nothing.set_visible(false);
        self.options.set_visible(true);
        self.bar.set_visible(true);
        self.options.set_title(&glib::markup_escape_text(&share.scope));
        let ways: Vec<_> = share.ways.iter().map(|way| way.label.as_str()).collect();
        fill_row(&self.way, &ways, |at| Some(share.ways[at].way) == share.choice.way);
        self.style.set_visible(share.has_style);
        if let Some(at) = self
            .styles
            .iter()
            .position(|id| Some(id) == share.choice.style.as_ref())
        {
            self.style.set_selected(at as u32);
        }
        let formats: Vec<_> = share.formats.iter().map(|format| format.label.as_str()).collect();
        fill_row(&self.format, &formats, |at| {
            Some(share.formats[at].format) == share.choice.format
        });
        for row in &self.switches {
            row.set_visible(share.choice.way == Some(HomeShareAs::Pack));
        }
        clear(&self.preview);
        let shown = gtk::Box::new(gtk::Orientation::Vertical, design::GAP_GROUP);
        shown.add_css_class("card");
        shown.add_css_class("ibis-state-card");
        for line in &share.preview {
            let entry = label(line);
            if share.choice.way == Some(HomeShareAs::ReferenceFile) {
                entry.add_css_class("monospace");
            }
            shown.append(&entry);
        }
        if let Some(more) = &share.more {
            shown.append(&dim(more));
        }
        self.preview.append(&shown);
        if let Some(detail) = &share.detail {
            let detail = dim(detail);
            detail.add_css_class("caption");
            self.preview.append(&detail);
        }
        let copies = matches!(share.main, HomeShareMain::Copy);
        self.main
            .set_label(if copies { &self.words.copy } else { &self.words.save_as });
        // While something waits for a yes, that is the only question below.
        let agreed = share.acknowledge.is_none();
        self.copy.set_visible(agreed && !copies && share.can_copy);
        self.save.set_visible(agreed && copies);
        self.open.set_visible(agreed);
        if share.handoff.is_none() {
            self.hold();
        }
        self.filling.set(false);
    }

    /// Nothing to hand over: the person has to agree first, or choose again.
    fn hold(&self) {
        for part in [
            self.main.upcast_ref::<gtk::Widget>(),
            self.copy.upcast_ref(),
            self.save.upcast_ref(),
            self.open.upcast_ref(),
        ] {
            part.set_sensitive(false);
        }
    }
}

fn clear(list: &gtk::Box) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

/// New names only when they differ, so an open list and the keyboard's place stay.
fn fill_row(row: &adw::ComboRow, names: &[&str], chosen: impl Fn(usize) -> bool) {
    row.set_visible(!names.is_empty());
    let same = row.model().is_some_and(|list| {
        list.n_items() as usize == names.len()
            && names.iter().enumerate().all(|(at, name)| {
                list.item(at as u32)
                    .and_downcast::<gtk::StringObject>()
                    .is_some_and(|item| item.string() == *name)
            })
    });
    if !same {
        row.set_model(Some(&gtk::StringList::new(names)));
    }
    if let Some(at) = (0..names.len()).find(|at| chosen(*at)) {
        row.set_selected(at as u32);
    }
}

/// A folder picker only chooses the parent, so nothing in it is ever replaced.
fn copy_pack(source: &gio::File, destination: &gio::File) -> Result<(), glib::Error> {
    let cancel = gio::Cancellable::NONE;
    if source.query_file_type(gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, cancel) != gio::FileType::Directory {
        return source.copy(destination, gio::FileCopyFlags::NONE, cancel, None);
    }
    destination.make_directory(cancel)?;
    let children = source.enumerate_children("standard::name", gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS, cancel)?;
    while let Some(child) = children.next_file(cancel)? {
        let name = child.name();
        copy_pack(&source.child(&name), &destination.child(&name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_copies_staged_bytes_without_replacing_an_existing_pack() {
        let folder = glib::mkdtemp(std::env::temp_dir().join("ibis-pack-test-XXXXXX")).unwrap();
        let staged = folder.join("stage");
        std::fs::create_dir(&staged).unwrap();
        std::fs::write(staged.join("reading-list.txt"), b"Invented reference").unwrap();
        let saved = folder.join("saved");
        let source = gio::File::for_path(&staged);
        let destination = gio::File::for_path(&saved);
        copy_pack(&source, &destination).unwrap();
        std::fs::write(staged.join("reading-list.txt"), b"New pack").unwrap();
        assert!(copy_pack(&source, &destination).is_err());
        assert_eq!(
            std::fs::read(saved.join("reading-list.txt")).unwrap(),
            b"Invented reference"
        );
        assert_eq!(std::fs::read(staged.join("reading-list.txt")).unwrap(), b"New pack");
        // The staged folder could have become a file while the chooser was open.
        let list = folder.join("list.txt");
        std::fs::write(&list, b"Old list").unwrap();
        let file = gio::File::for_path(staged.join("reading-list.txt"));
        assert!(copy_pack(&file, &gio::File::for_path(&list)).is_err());
        assert_eq!(std::fs::read(&list).unwrap(), b"Old list");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
