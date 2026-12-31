//! The application theme and the artwork exported to the desktop tray.
use crate::layout_tokens::{self as layout, design};
use gtk::prelude::{IsA, WidgetExt};
use gtk::{gdk, gdk_pixbuf::Pixbuf, gio, glib};
use ibis_core::contract::{
    picker::PickerRowKind,
    settings::{Accent, Appearance, PickerSize},
};
use ibis_engine::{picker::layout::picker_frame, settings::declaration::Platform};
use std::{cell::Cell, fs, path::PathBuf};

const THEME: &str = "/org/ibiscite/Ibis/icons";
pub const SYMBOLIC_NAME: &str = concat!(env!("IBIS_GTK_APPLICATION_ID"), "-symbolic");
const MARK: &[u8] = include_bytes!("../../../brand/exports/png/ibis-mark-512.png");

pub fn register() {
    gio::resources_register_include!("icons.gresource").expect("register Ibis icon resource");
    let display = gdk::Display::default().expect("GTK has a display");
    gtk::IconTheme::for_display(&display).add_resource_path(THEME);
    let style = gtk::CssProvider::new();
    // The design roles come first, so style.css reads them as var(--ibis-…).
    style.load_from_string(&format!(
        "{}{}{}",
        include_str!("tokens.css"),
        include_str!("style.css"),
        scaled_css()
    ));
    gtk::style_context_add_provider_for_display(&display, &style, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    follow_style(&display);
    // A PDF can open before the picker ever does, which otherwise brings the settings.
    let (appearance, accent) = ibis_native::language::look();
    use_look(appearance, accent);
    gtk::Window::set_default_icon_name(crate::application_id());
}

/// Sizes from the shared layout (docs/design/layout.md) that grow with the text size.
const SCALED: &[(&str, &str, u32)] = &[
    (".ibis-header", "min-height", layout::PICKER_HEADER),
    (".ibis-search", "min-height", design::SEARCH_HEIGHT as u32),
    (".ibis-search", "font-size", design::SEARCH_TEXT as u32),
    // The buttons sit inside the row's padding, off the line above them.
    (
        ".ibis-action-row",
        "min-height",
        layout::PICKER_ACTION_ROW - 2 * crate::layout_tokens::design::GAP_RELATED as u32,
    ),
    // The card starts halfway into the picker inset. Its content completes
    // that inset, as on the Mac. GTK adds padding outside the minimum size.
    (".ibis-shelf", "margin", layout::PICKER_INSET / 2),
    (".ibis-shelf", "padding", layout::PICKER_INSET / 2),
    (
        ".ibis-shelf",
        "min-height",
        layout::PICKER_PREVIEW_ONE_LINE - layout::PICKER_INSET,
    ),
    (".ibis-count", "min-height", layout::PICKER_PREVIEW_ONE_LINE / 2),
    (
        ".ibis-count",
        "min-width",
        layout::PICKER_PREVIEW_ONE_LINE / 2 - layout::PICKER_INSET / 2,
    ),
    (".ibis-count", "padding-left", layout::PICKER_INSET / 4),
    (".ibis-count", "padding-right", layout::PICKER_INSET / 4),
    (".ibis-results > row", "min-height", layout::PICKER_ROW_SMALL),
    (
        ".ibis-results.ibis-medium > row",
        "min-height",
        layout::PICKER_ROW_MEDIUM,
    ),
    (".ibis-results.ibis-large > row", "min-height", layout::PICKER_ROW_LARGE),
    (
        ".ibis-results > row.ibis-command",
        "min-height",
        layout::PICKER_PALETTE_ROW,
    ),
    (".ibis-keycap", "font-size", design::BYLINE_TEXT as u32),
    (".ibis-row-byline", "font-size", design::BYLINE_TEXT as u32),
];

const PICKER_TYPE_CLASSES: [(PickerSize, &str); 2] = [
    (PickerSize::Compact, "ibis-picker-compact"),
    (PickerSize::Large, "ibis-picker-large"),
];

pub(crate) fn apply_picker_type(widget: &impl IsA<gtk::Widget>, preset: PickerSize) {
    for (size, class) in PICKER_TYPE_CLASSES {
        if preset == size {
            widget.add_css_class(class);
        } else {
            widget.remove_css_class(class);
        }
    }
}

pub(crate) fn picker_type_scale(size: PickerSize) -> f64 {
    f64::from(picker_frame(Platform::Linux, size).width)
        / f64::from(picker_frame(Platform::Linux, PickerSize::Standard).width)
}

/// Scale the picker roles with the text size set on the window.
fn scaled_css() -> String {
    let mut css = String::new();
    for (size, class) in PICKER_TYPE_CLASSES {
        let percent = 100. * picker_type_scale(size);
        css.push_str(&format!(
            ".{class}:not(.ibis-text-smaller):not(.ibis-text-larger) {{ font-size: {percent:.4}%; }}\n"
        ));
    }
    // Native body text, including the desktop font setting, is the unit.
    // The window's font-size already accounts for the app preference.
    for (selector, property, pixels) in SCALED {
        let em = f64::from(*pixels) / f64::from(design::ROW_TITLE_TEXT);
        css.push_str(&format!("{selector} {{ {property}: {em:.3}em; }}\n"));
    }
    css
}

/// High contrast uses the system foreground for symbolic marks and its own dimming.
fn follow_style(display: &gdk::Display) {
    let style = gtk::CssProvider::new();
    let apply = glib::clone!(
        #[strong]
        display,
        move |manager: &adw::StyleManager| {
            apply_accent();
            gtk::style_context_remove_provider_for_display(&display, &style);
            if !manager.is_high_contrast() {
                let scarlet = if manager.is_dark() { "#F2552F" } else { "#C23A1C" };
                // Adwaita's default 55% dimming gives about 3:1 on the light surface.
                style.load_from_string(&format!(
                    "window {{ --dim-opacity: 75%; }}\n\
                     .ibis-mark, .ibis-quote, .ibis-search-bird > image.left {{ color: {scarlet}; }}"
                ));
                gtk::style_context_add_provider_for_display(&display, &style, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            }
        }
    );
    let manager = adw::StyleManager::default();
    apply(&manager);
    manager.connect_dark_notify(apply.clone());
    manager.connect_high_contrast_notify(apply);
}

thread_local! {
    static BRAND: Cell<bool> = const { Cell::new(false) };
    static IBIS_ACCENT: gtk::CssProvider = {
        let provider = gtk::CssProvider::new();
        // libadwaita's own rule for the accent's text shade in light and dark. Themes such as
        // Yaru set that shade outright, so it is restated here to follow the scarlet.
        provider.load_from_string(
            ":root { --accent-bg-color: #C23A1C; \
             --accent-color: oklab(from var(--accent-bg-color) var(--standalone-color-oklab)); }",
        );
        provider
    };
}

/// Settings > Appearance, and Accent: the system's accent, or Ibis's scarlet, for selection, Copy and switches.
pub fn use_look(appearance: Appearance, accent: Accent) {
    adw::StyleManager::default().set_color_scheme(match appearance {
        Appearance::System => adw::ColorScheme::Default,
        Appearance::Light => adw::ColorScheme::ForceLight,
        Appearance::Dark => adw::ColorScheme::ForceDark,
    });
    BRAND.set(accent == Accent::Ibis);
    apply_accent();
}

fn apply_accent() {
    let Some(display) = gdk::Display::default() else { return };
    IBIS_ACCENT.with(|provider| {
        gtk::style_context_remove_provider_for_display(&display, provider);
        if BRAND.get() && !adw::StyleManager::default().is_high_contrast() {
            gtk::style_context_add_provider_for_display(&display, provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    });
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
        // One fixed folder per app, so a run that ends without cleaning up
        // (a crash, a forced quit) leaves nothing new behind next time.
        let directory = Self(glib::user_runtime_dir().join(format!("ibis-icons-{}", env!("IBIS_GTK_APPLICATION_ID"))));
        fs::create_dir_all(&directory.0).ok()?;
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

/// What a reference is, in Adwaita icons, matching the Mac's SF Symbols and Windows' Fluent glyphs.
pub fn type_icon(kind: PickerRowKind, item_type: Option<&str>) -> &'static str {
    match (kind, item_type) {
        (PickerRowKind::Article | PickerRowKind::Thesis | PickerRowKind::Report, _) => "x-office-document-symbolic",
        (PickerRowKind::Book | PickerRowKind::Chapter, _) => "accessories-dictionary-symbolic",
        (PickerRowKind::Web, _) => "web-browser-symbolic",
        (_, Some("motion_picture" | "broadcast")) => "video-x-generic-symbolic",
        (_, Some("song")) => "audio-x-generic-symbolic",
        (_, Some("software")) => "application-x-executable-symbolic",
        _ => "text-x-generic-symbolic",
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
        assert_eq!(
            icon.file().unwrap().path().unwrap(),
            panel.0.join(format!("{SYMBOLIC_NAME}.svg"))
        );
    }
}
