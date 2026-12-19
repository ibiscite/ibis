//! Preview the local attachments the picker resolved. Poppler renders one page at
//! a time, outside the GTK process. No document or page is copied to disk.
use super::{design, open_link, word, word_with};
use adw::prelude::*;
use gtk::{gdk, gio, glib};
use std::{cell::RefCell, path::Path, rc::Rc, time::Duration};

async fn poppler(tool: &str, args: &[&str], path: &Path) -> Option<glib::Bytes> {
    let program = ibis_os::tools::find(tool)?;
    let launcher =
        gio::SubprocessLauncher::new(gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE);
    launcher.setenv("LC_ALL", "C", true);
    let mut argv = vec![program.as_os_str()];
    argv.extend(args.iter().map(std::ffi::OsStr::new));
    argv.push(path.as_os_str());
    let process = launcher.spawn(&argv).ok()?;
    // Dropping a page request, including on timeout, stops the renderer too.
    struct Running(gio::Subprocess);
    impl Drop for Running {
        fn drop(&mut self) {
            self.0.force_exit();
        }
    }
    let child = Running(process);
    let (out, _) = glib::future_with_timeout(Duration::from_secs(10), child.0.communicate_future(None))
        .await
        .ok()?
        .ok()?;
    out.filter(|_| child.0.is_successful())
}

async fn pages(path: &Path) -> Option<i32> {
    let info = poppler("pdfinfo", &[], path).await?;
    String::from_utf8_lossy(&info)
        .lines()
        .find_map(|line| line.strip_prefix("Pages:")?.trim().parse().ok())
        .filter(|count| *count > 0)
}

async fn render(path: &Path, page: i32) -> Option<glib::Bytes> {
    let page = page.to_string();
    poppler(
        "pdftoppm",
        &["-png", "-singlefile", "-scale-to", "1600", "-f", &page, "-l", &page],
        path,
    )
    .await
}

pub fn show(parent: &gtk::Widget, uris: Vec<String>) -> bool {
    let files: Vec<_> = uris.iter().map(|uri| gio::File::for_uri(uri)).collect();
    if files.is_empty() || files.iter().any(|file| file.path().is_none()) {
        return false;
    }
    let names: Vec<_> = files.iter().filter_map(|file| file.basename()).collect();
    let names: Vec<_> = names.iter().map(|name| name.to_string_lossy()).collect();
    let choose = gtk::DropDown::from_strings(&names.iter().map(|name| name.as_ref()).collect::<Vec<_>>());
    choose.set_visible(files.len() > 1);
    choose.update_property(&[gtk::accessible::Property::Label(&word("picker-row-quick-look-pdf"))]);
    let picture = gtk::Picture::builder().can_shrink(true).build();
    let problem = gtk::Label::builder().wrap(true).build();
    let spinner = adw::Spinner::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    let stack = gtk::Stack::new();
    stack.add_child(&spinner);
    stack.add_child(&problem);
    stack.add_child(&picture);
    let page = gtk::SpinButton::with_range(1., 1., 1.);
    page.set_numeric(true);
    page.update_property(&[gtk::accessible::Property::Label(&word("reader-page-in-view"))]);
    let position = gtk::Label::new(None);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, design::GAP_GROUP);
    controls.append(&page);
    controls.append(&position);
    let bar = gtk::ActionBar::new();
    bar.set_center_widget(Some(&controls));
    let header = adw::HeaderBar::new();
    if files.len() > 1 {
        header.set_title_widget(Some(&choose));
    }
    let open = gtk::Button::builder()
        .icon_name("document-open-symbolic")
        .tooltip_text(word("picker-row-open-pdf"))
        .build();
    header.pack_start(&open);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&stack));
    view.add_bottom_bar(&bar);
    let dialog = adw::Dialog::builder()
        .title(word("picker-row-quick-look-pdf"))
        .content_width(640)
        .content_height(720)
        .child(&view)
        .build();
    open.connect_clicked(glib::clone!(
        #[strong]
        choose,
        #[weak]
        dialog,
        #[weak]
        page,
        #[weak]
        problem,
        #[weak]
        stack,
        move |_| {
            if let Some(uri) = uris.get(choose.selected() as usize)
                && open_link(uri, std::num::NonZeroU32::new(page.value_as_int() as u32))
            {
                dialog.close();
            } else {
                problem.set_text(&word("picker-native-request-failed"));
                stack.set_visible_child(&problem);
            }
        }
    ));
    let job = Rc::new(RefCell::new(None::<glib::JoinHandle<()>>));
    let draw = glib::clone!(
        #[strong]
        job,
        #[weak]
        page,
        #[strong]
        choose,
        move |reset: bool| {
            if let Some(old) = job.take() {
                old.abort();
            }
            let Some(path) = files.get(choose.selected() as usize).and_then(|file| file.path()) else {
                return;
            };
            stack.set_visible_child(&spinner);
            let index = if reset { 1 } else { page.value_as_int() };
            if reset {
                page.set_sensitive(false);
                position.set_text("");
            }
            let picture = picture.clone();
            let problem = problem.clone();
            let stack = stack.clone();
            let position = position.clone();
            job.replace(Some(glib::spawn_future_local(async move {
                if reset {
                    let Some(count) = pages(&path).await else {
                        problem.set_text(&word("picker-native-request-failed"));
                        stack.set_visible_child(&problem);
                        return;
                    };
                    page.set_range(1., f64::from(count));
                    page.set_value(1.);
                    page.set_sensitive(count > 1);
                }
                let label = word_with(
                    "reader-page-of",
                    &[
                        ("index", &index.to_string()),
                        ("count", &page.adjustment().upper().to_string()),
                    ],
                );
                position.set_text(&label);
                if let Some(texture) = render(&path, index)
                    .await
                    .and_then(|bytes| gdk::Texture::from_bytes(&bytes).ok())
                {
                    picture.set_alternative_text(Some(&label));
                    picture.set_paintable(Some(&texture));
                    stack.set_visible_child(&picture);
                } else {
                    problem.set_text(&word_with("reader-page-unavailable", &[("index", &index.to_string())]));
                    stack.set_visible_child(&problem);
                }
            })));
        }
    );
    let draw = Rc::new(draw);
    draw(true);
    page.connect_value_changed(glib::clone!(
        #[strong]
        draw,
        move |page| {
            if page.is_sensitive() {
                draw(false);
            }
        }
    ));
    choose.connect_selected_notify(glib::clone!(
        #[weak]
        draw,
        move |_| draw(true)
    ));
    dialog.connect_closed(move |_| {
        if let Some(old) = job.take() {
            old.abort();
        }
    });
    dialog.present(Some(parent));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires Poppler"]
    fn renders_a_page_of_the_invented_notebook() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/native-macos/tidal-notebook.pdf");
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| {
                context.block_on(async {
                    assert_eq!(pages(&file).await, Some(3));
                    assert!(render(&file, 2).await.unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
                })
            })
            .unwrap();
    }
}
