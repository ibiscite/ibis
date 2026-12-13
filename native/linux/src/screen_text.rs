//! Search from Screen on Linux. GNOME's screenshot portal takes the whole
//! screen, Ibis lets the person drag over the part to read, as the Mac's
//! snip does, and Tesseract reads its words on this computer. The engine
//! turns the lines into a search, as it does for the Mac's and Windows'
//! readers. The screenshot file the portal leaves is removed at once.
use crate::layout_tokens::design;
use crate::{desktop_focus, portal, shortcut::Parent};
use gtk::prelude::*;
use gtk::{gdk, gdk_pixbuf, gio, glib};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

pub enum Failure {
    /// The person cancelled capture or area selection.
    Cancelled,
    /// The desktop offers no screenshot tool to Ibis.
    NoCapture,
    /// Tesseract is not installed, or could not read the image.
    NoReader,
}

/// A drag in widget pixels: where it began and how far it went.
type Drag = (f64, f64, f64, f64);

/// The smallest area worth reading, in screen pixels.
const MIN_AREA: f64 = 8.0;

/// Let the person choose an area of the screen and read its lines.
pub async fn read(window: &gtk::Window, app: &gtk::Application, language: &str) -> Result<Vec<String>, Failure> {
    if desktop_focus::is_wayland(&WidgetExt::display(window)) && !portal::screenshot_granted().await {
        // GNOME needs a visible parent for its access question. Its first
        // capture can include the picker, so discard it before hiding.
        window.present();
        let surface = window.surface().ok_or(Failure::NoCapture)?;
        let parent = Parent::export(surface).await.ok_or(Failure::NoCapture)?;
        let (path, asked) = capture(&parent.identifier()).await?;
        remove_capture(&path, asked);
    }

    window.set_visible(false);
    // Let the compositor take the picker off the screen before the capture.
    glib::timeout_future(Duration::from_millis(200)).await;
    let (path, asked) = capture("").await?;
    let screen = gdk_pixbuf::Pixbuf::from_file(&path).map_err(|_| Failure::NoCapture);
    remove_capture(&path, asked);
    let screen = screen?;
    let (x, y, width, height) = choose_area(app, &screen).await.ok_or(Failure::Cancelled)?;
    let part = screen.new_subpixbuf(x, y, width, height);
    let file = glib::user_runtime_dir().join(format!("ibis-screen-{}.png", std::process::id()));
    part.savev(&file, "png", &[]).map_err(|_| Failure::NoReader)?;
    let read = recognize(&file, language).await;
    let _ = std::fs::remove_file(&file);
    read
}

async fn capture(parent: &str) -> Result<(PathBuf, SystemTime), Failure> {
    let asked = SystemTime::now();
    let uri = portal::screenshot(parent).await.map_err(|failure| match failure {
        portal::Failure::Refused => Failure::Cancelled,
        portal::Failure::Unavailable => Failure::NoCapture,
    })?;
    let path = gio::File::for_uri(&uri).path().ok_or(Failure::NoCapture)?;
    Ok((path, asked))
}

/// The portal saves every capture as a file (GNOME: ~/Pictures/Screenshots).
/// Remove the one it just made for Ibis, and nothing older.
fn remove_capture(path: &Path, asked: SystemTime) {
    let made_now = std::fs::metadata(path)
        .and_then(|found| found.modified())
        .is_ok_and(|modified| {
            modified.duration_since(asked).is_ok() || asked.duration_since(modified).is_ok_and(|age| age.as_secs() < 2)
        });
    let picture = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png") || extension.eq_ignore_ascii_case("jpg"));
    if made_now && picture {
        let _ = std::fs::remove_file(path);
    }
}

/// Show the screenshot over the whole screen and let the person drag over
/// the part to read. Escape or a click without a drag cancels. Answers the
/// area in the screenshot's pixels.
async fn choose_area(app: &gtk::Application, screen: &gdk_pixbuf::Pixbuf) -> Option<(i32, i32, i32, i32)> {
    let picture = gtk::Picture::for_paintable(&gdk::MemoryTexture::new(
        screen.width(),
        screen.height(),
        if screen.has_alpha() {
            gdk::MemoryFormat::R8g8b8a8
        } else {
            gdk::MemoryFormat::R8g8b8
        },
        &screen.read_pixel_bytes(),
        usize::try_from(screen.rowstride()).ok()?,
    ));
    picture.set_content_fit(gtk::ContentFit::Fill);
    let shade = gtk::DrawingArea::new();
    let overlay = gtk::Overlay::builder().child(&picture).build();
    overlay.add_overlay(&shade);
    let window = gtk::Window::builder()
        .application(app)
        .decorated(false)
        .child(&overlay)
        .cursor(&gdk::Cursor::from_name("crosshair", None)?)
        .build();
    // One line says what to do, as GNOME's own screenshot tool does.
    let hint = gtk::Label::builder()
        .label(crate::word("picker-native-screen-area"))
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Start)
        .margin_top(design::GAP_PAGE)
        .css_classes(["osd", "toolbar"])
        .can_target(false)
        .build();
    overlay.add_overlay(&hint);
    window.update_property(&[gtk::accessible::Property::Label(&crate::word(
        "picker-native-screen-area",
    ))]);

    let drag: Rc<Cell<Option<Drag>>> = Rc::default();
    let (send, chosen) = tokio::sync::oneshot::channel::<Option<Drag>>();
    let send = Rc::new(RefCell::new(Some(send)));
    let finish = {
        let send = Rc::clone(&send);
        let window = window.clone();
        move |area: Option<Drag>| {
            if let Some(send) = send.borrow_mut().take() {
                let _ = send.send(area);
            }
            window.close();
        }
    };
    shade.set_draw_func(glib::clone!(
        #[strong]
        drag,
        move |_, cairo, width, height| {
            cairo.set_source_rgba(0.0, 0.0, 0.0, 0.35);
            cairo.rectangle(0.0, 0.0, f64::from(width), f64::from(height));
            if let Some((x, y, dx, dy)) = drag.get() {
                // Even-odd fill leaves the chosen area clear.
                cairo.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
                cairo.rectangle(x.min(x + dx), y.min(y + dy), dx.abs(), dy.abs());
            }
            let _ = cairo.fill();
        }
    ));
    let gesture = gtk::GestureDrag::new();
    gesture.connect_drag_begin(glib::clone!(
        #[strong]
        drag,
        #[weak]
        shade,
        move |_, x, y| {
            drag.set(Some((x, y, 0.0, 0.0)));
            shade.queue_draw();
        }
    ));
    gesture.connect_drag_update(glib::clone!(
        #[strong]
        drag,
        #[weak]
        shade,
        move |_, dx, dy| {
            if let Some((x, y, _, _)) = drag.get() {
                drag.set(Some((x, y, dx, dy)));
                shade.queue_draw();
            }
        }
    ));
    {
        let finish = finish.clone();
        let drag = Rc::clone(&drag);
        gesture.connect_drag_end(move |_, _, _| finish(drag.get()));
    }
    shade.add_controller(gesture);
    let keys = gtk::EventControllerKey::new();
    {
        let finish = finish.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                finish(None);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(keys);
    window.connect_close_request(move |_| {
        finish(None);
        glib::Propagation::Proceed
    });
    window.fullscreen();
    window.present();

    let (x, y, dx, dy) = chosen.await.ok().flatten()?;
    if dx.abs() < MIN_AREA || dy.abs() < MIN_AREA {
        return None;
    }
    // The screenshot fills the window, so one scale per axis maps the drag.
    let scale_x = f64::from(screen.width()) / f64::from(shade.width().max(1));
    let scale_y = f64::from(screen.height()) / f64::from(shade.height().max(1));
    area_in_pixels((x, y, dx, dy), (scale_x, scale_y), (screen.width(), screen.height()))
}

/// A drag in widget pixels as a whole-pixel area of the screenshot, clamped
/// to it.
fn area_in_pixels(
    (x, y, dx, dy): Drag,
    (scale_x, scale_y): (f64, f64),
    (width, height): (i32, i32),
) -> Option<(i32, i32, i32, i32)> {
    let left = (x.min(x + dx) * scale_x).floor().clamp(0.0, f64::from(width));
    let top = (y.min(y + dy) * scale_y).floor().clamp(0.0, f64::from(height));
    let right = (x.max(x + dx) * scale_x).ceil().clamp(0.0, f64::from(width));
    let bottom = (y.max(y + dy) * scale_y).ceil().clamp(0.0, f64::from(height));
    #[allow(clippy::cast_possible_truncation)]
    let area = (left as i32, top as i32, (right - left) as i32, (bottom - top) as i32);
    (area.2 > 0 && area.3 > 0).then_some(area)
}

/// Read the lines of an image with Tesseract, in English and, when its data
/// is installed, the interface language.
/// Tesseract is found where the PDF page helper finds it, not on `PATH`.
pub async fn recognize(image: &Path, language: &str) -> Result<Vec<String>, Failure> {
    let tesseract = ibis_os::tools::find("tesseract").ok_or(Failure::NoReader)?;
    let tesseract = tesseract.to_str().ok_or(Failure::NoReader)?;
    let installed = run(&[tesseract, "--list-langs"]).await.ok_or(Failure::NoReader)?;
    let languages = languages(&installed, language);
    let image = image.to_str().ok_or(Failure::NoReader)?;
    let text = run(&[tesseract, image, "stdout", "-l", &languages])
        .await
        .ok_or(Failure::NoReader)?;
    Ok(lines(&text))
}

async fn run(arguments: &[&str]) -> Option<String> {
    let arguments: Vec<&std::ffi::OsStr> = arguments.iter().map(|argument| argument.as_ref()).collect();
    let process = gio::Subprocess::newv(
        &arguments,
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    )
    .ok()?;
    let (output, _) = process.communicate_utf8_future(None).await.ok()?;
    process.is_successful().then_some(output?.to_string())
}

/// Tesseract's names for the interface languages Ibis speaks.
fn tesseract_name(language: &str) -> Option<&'static str> {
    Some(match language.split(['-', '_']).next()? {
        "ar" => "ara",
        "es" => "spa",
        "ja" => "jpn",
        "zh" => "chi_sim",
        _ => return None,
    })
}

/// `eng`, plus the interface language when `tesseract --list-langs` names it.
fn languages(installed: &str, language: &str) -> String {
    let installed: Vec<&str> = installed.lines().skip(1).map(str::trim).collect();
    let mut chosen = vec!["eng"];
    if let Some(name) = tesseract_name(language).filter(|name| installed.contains(name)) {
        chosen.push(name);
    }
    chosen.join("+")
}

fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_interface_language_when_installed() {
        let installed = "List of available languages in \"/usr/share/tesseract-ocr/5/tessdata/\" (3):\neng\njpn\nosd\n";
        assert_eq!(languages(installed, "ja"), "eng+jpn");
        assert_eq!(languages(installed, "es-ES"), "eng");
        assert_eq!(languages(installed, "en-US"), "eng");
    }

    #[test]
    fn maps_a_drag_to_screenshot_pixels() {
        // A drag up and left on a half-size view of a 200 by 100 screenshot.
        assert_eq!(
            area_in_pixels((60.0, 40.0, -50.0, -30.0), (2.0, 2.0), (200, 100)),
            Some((20, 20, 100, 60))
        );
        // Past the edge is cut to the screenshot.
        assert_eq!(
            area_in_pixels((90.0, 40.0, 50.0, 30.0), (2.0, 2.0), (200, 100)),
            Some((180, 80, 20, 20))
        );
    }

    #[test]
    fn keeps_the_words_of_each_line() {
        assert_eq!(
            lines("  Lantern   gardens \n\n\u{c}2024\n"),
            ["Lantern gardens", "2024"]
        );
    }
}
