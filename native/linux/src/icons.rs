//! The application theme and the artwork exported to the desktop tray.
use gtk::{gdk, gdk_pixbuf::Pixbuf, gio, glib};
use std::{fs, path::PathBuf};

const THEME: &str = "/org/ibiscite/Ibis/icons";
pub const SYMBOLIC_NAME: &str = concat!(env!("IBIS_GTK_APPLICATION_ID"), "-symbolic");
const MARK: &[u8] = include_bytes!("../../../brand/exports/png/ibis-mark-512.png");
const MARK_ON_DARK: &[u8] = include_bytes!("../../../brand/exports/png/ibis-mark-on-dark-512.png");

pub fn register() {
    gio::resources_register_include!("icons.gresource").expect("register Ibis icon resource");
    let display = gdk::Display::default().expect("GTK has a display");
    gtk::IconTheme::for_display(&display).add_resource_path(THEME);
    gtk::Window::set_default_icon_name(crate::application_id());
}

pub fn search_mark(dark: bool) -> gdk::Texture {
    let artwork: &[u8] = if dark {
        include_bytes!("../../../brand/exports/png/ibis-picker-mark-dark-64.png")
    } else {
        include_bytes!("../../../brand/exports/png/ibis-picker-mark-light-64.png")
    };
    gdk::Texture::for_pixbuf(&scale_mark(artwork, 32))
}

pub fn welcome_mark() -> gtk::Image {
    let image = gtk::Image::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .build();
    let style = adw::StyleManager::default();
    let update = |image: &gtk::Image, dark| {
        let artwork = if dark { MARK_ON_DARK } else { MARK };
        let texture = gdk::Texture::for_pixbuf(&scale_mark(artwork, 52));
        image.set_paintable(Some(&texture));
    };
    update(&image, style.is_dark());
    style.connect_dark_notify(glib::clone!(
        #[weak]
        image,
        move |style| update(&image, style.is_dark())
    ));
    image
}

fn scale_mark(artwork: &'static [u8], size: i32) -> Pixbuf {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(artwork));
    Pixbuf::from_stream_at_scale(&stream, size, size, true, gio::Cancellable::NONE).expect("load embedded Ibis mark")
}

pub fn tray_pixmaps() -> Vec<(i32, i32, Vec<u8>)> {
    [16, 22, 24, 32, 48]
        .into_iter()
        .map(|size| {
            let pixbuf = scale_mark(MARK, size);
            assert!(pixbuf.has_alpha(), "the embedded Ibis mark is RGBA");
            let pixels = pixbuf.read_pixel_bytes();
            // GdkPixbuf stores RGBA with row padding. StatusNotifierItem uses packed, network-order ARGB32.
            let argb = pixels
                .chunks(pixbuf.rowstride() as usize)
                .flat_map(|row| row[..size as usize * 4].as_chunks::<4>().0)
                .flat_map(|pixel| [pixel[3], pixel[0], pixel[1], pixel[2]])
                .collect();
            (size, size, argb)
        })
        .collect()
}

pub struct PanelTheme(PathBuf);

impl PanelTheme {
    /// The tray host runs outside our process and cannot read our GResource.
    pub fn export() -> Option<Self> {
        let svg = gio::resources_lookup_data(
            &format!("{THEME}/scalable/status/{SYMBOLIC_NAME}.svg"),
            gio::ResourceLookupFlags::NONE,
        )
        .expect("load symbolic Ibis mark");
        let directory = Self(glib::mkdtemp(glib::user_runtime_dir().join("ibis-icons-XXXXXX"))?);
        fs::write(directory.0.join(format!("{SYMBOLIC_NAME}.svg")), svg).ok()?;
        Some(directory)
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap_or_default()
    }
}

impl Drop for PanelTheme {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join(format!("{SYMBOLIC_NAME}.svg")));
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::prelude::*;

    #[gtk::test]
    #[ignore = "requires a disposable GTK display"]
    fn uninstalled_icons_resolve_by_name() {
        register();
        let theme = gtk::IconTheme::for_display(&gdk::Display::default().unwrap());
        assert!(theme.has_icon(crate::application_id()));
        assert!(theme.has_icon(SYMBOLIC_NAME));
        let panel = PanelTheme::export().unwrap();
        let theme = gtk::IconTheme::new();
        theme.add_search_path(panel.path());
        let icon = theme.lookup_icon(
            SYMBOLIC_NAME,
            &[],
            16,
            1,
            gtk::TextDirection::Ltr,
            gtk::IconLookupFlags::empty(),
        );
        assert!(icon.is_symbolic());
        assert_eq!(
            icon.file().unwrap().path().unwrap(),
            panel.0.join(format!("{SYMBOLIC_NAME}.svg"))
        );
    }
}
