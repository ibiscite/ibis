//! The application theme and the artwork exported to the desktop tray.
use crate::layout_tokens::{self as layout, design};
use gtk::{gdk, gdk_pixbuf::Pixbuf, gio, glib};
use ibis_core::contract::picker::{PickerActionId, PickerRowKind};
use std::{cell::Cell, fs, path::PathBuf};

const THEME: &str = "/org/ibiscite/Ibis/icons";
pub const SYMBOLIC_NAME: &str = concat!(env!("IBIS_GTK_APPLICATION_ID"), "-symbolic");
const MARK: &[u8] = include_bytes!("../../../brand/exports/png/ibis-mark-512.png");
const MARK_ON_DARK: &[u8] = include_bytes!("../../../brand/exports/png/ibis-mark-on-dark-512.png");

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
    (".ibis-results > row", "min-height", layout::PICKER_COMPACT_ROW),
    (".ibis-results.ibis-comfortable > row", "min-height", layout::PICKER_ROW),
    (
        ".ibis-results.ibis-commands > row",
        "min-height",
        layout::PICKER_PALETTE_ROW,
    ),
    (".ibis-keycap", "font-size", design::BYLINE_TEXT as u32),
    (".ibis-row-byline", "font-size", design::BYLINE_TEXT as u32),
];

/// Scale the picker roles with the text size set on the window.
fn scaled_css() -> String {
    let mut css = String::new();
    // Native body text, including the desktop font setting, is the unit.
    // The window's font-size already accounts for the app preference.
    for (selector, property, pixels) in SCALED {
        let em = f64::from(*pixels) / f64::from(design::ROW_TITLE_TEXT);
        css.push_str(&format!("{selector} {{ {property}: {em:.3}em; }}\n"));
    }
    css
}

/// The dark mark and Ibis's dimming follow libadwaita's style, since GTK 4.14 reads no @media.
fn follow_style(display: &gdk::Display) {
    // The flat bird takes Scarlet 400 on dark.
    let dark = gtk::CssProvider::new();
    dark.load_from_string(".ibis-mark, .ibis-quote { color: #F2552F; }");
    // Dimmed text and icons meet 4.5:1: libadwaita's 55% gives about 3:1 on the light surface.
    // High contrast keeps libadwaita's own, stronger value. libadwaita 1.6 dims through a variable.
    let dim = gtk::CssProvider::new();
    dim.load_from_string(if adw::minor_version() >= 6 {
        "window { --dim-opacity: 75%; }"
    } else {
        ".dim-label { opacity: 0.75; }"
    });
    let apply = glib::clone!(
        #[strong]
        display,
        move |manager: &adw::StyleManager| {
            apply_accent();
            for (provider, on) in [
                (&dark, manager.is_dark() && !manager.is_high_contrast()),
                (&dim, !manager.is_high_contrast()),
            ] {
                gtk::style_context_remove_provider_for_display(&display, provider);
                if on {
                    gtk::style_context_add_provider_for_display(
                        &display,
                        provider,
                        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                    );
                }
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

/// Settings > Accent: the system's accent, or Ibis's scarlet, for selection, Copy and switches.
pub fn use_accent(ibis: bool) {
    BRAND.set(ibis);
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

/// The bird at a size of its own, redrawn when the style turns dark or light.
pub fn mark_image(size: i32) -> gtk::Image {
    // An image draws its paintable at icon size unless told the mark's own size.
    let image = gtk::Image::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .pixel_size(size)
        .build();
    let style = adw::StyleManager::default();
    let update = move |image: &gtk::Image, dark| {
        let artwork = if dark { MARK_ON_DARK } else { MARK };
        let mark = scale_mark(artwork, size);
        let texture = gdk::MemoryTexture::new(
            mark.width(),
            mark.height(),
            gdk::MemoryFormat::R8g8b8a8,
            &mark.read_pixel_bytes(),
            mark.rowstride() as usize,
        );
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
        // One fixed folder per app, so a run that ends without cleaning up
        // (a crash, a forced quit) leaves nothing new behind next time.
        let runtime = glib::user_runtime_dir();
        sweep_old_folders(&runtime);
        let directory = Self(runtime.join(format!("ibis-icons-{}", env!("IBIS_GTK_APPLICATION_ID"))));
        fs::create_dir_all(&directory.0).ok()?;
        fs::write(directory.0.join(format!("{SYMBOLIC_NAME}.svg")), svg).ok()?;
        Some(directory)
    }

    pub fn path(&self) -> &str {
        self.0.to_str().unwrap_or_default()
    }
}

/// Earlier builds made a random `ibis-icons-XXXXXX` folder each run. Remove
/// those that hold only the mark.
fn sweep_old_folders(runtime: &std::path::Path) {
    let Ok(entries) = fs::read_dir(runtime) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(suffix) = name.to_str().and_then(|name| name.strip_prefix("ibis-icons-")) else {
            continue;
        };
        if suffix.len() == 6 && suffix.chars().all(|c| c.is_ascii_alphanumeric()) {
            let _ = fs::remove_file(entry.path().join(format!("{SYMBOLIC_NAME}.svg")));
            let _ = fs::remove_dir(entry.path());
        }
    }
}

impl Drop for PanelTheme {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join(format!("{SYMBOLIC_NAME}.svg")));
        let _ = fs::remove_dir(&self.0);
    }
}

/// The icon a command shows in Commands, chosen by what it does.
pub fn command_icon(id: PickerActionId) -> &'static str {
    match id {
        PickerActionId::RespondToNotice => "view-refresh-symbolic",
        PickerActionId::DismissNotice => "window-close-symbolic",
        PickerActionId::Toggle => "list-add-symbolic",
        PickerActionId::Page => "document-edit-symbolic",
        PickerActionId::Peek => "view-reveal-symbolic",
        PickerActionId::QuickLookPdf => "x-office-document-symbolic",
        PickerActionId::Format => "preferences-desktop-font-symbolic",
        PickerActionId::WhyFormat => "help-about-symbolic",
        PickerActionId::KeepOrder => "view-sort-ascending-symbolic",
        PickerActionId::Undo => "edit-undo-symbolic",
        PickerActionId::Redo => "edit-redo-symbolic",
        PickerActionId::StartOver => "edit-clear-all-symbolic",
        PickerActionId::ReopenLast => "document-open-recent-symbolic",
        PickerActionId::RowMenu => "view-more-symbolic",
        PickerActionId::Library => "accessories-dictionary-symbolic",
        PickerActionId::OpenIbisWindow => "window-new-symbolic",
        PickerActionId::ShareReferences => "send-to-symbolic",
        PickerActionId::VerifyCitations => "object-select-symbolic",
        PickerActionId::OpenSource => "document-open-symbolic",
        PickerActionId::OpenReference => "document-open-symbolic",
        PickerActionId::OpenAtPage => "x-office-document-symbolic",
        PickerActionId::RevealInZotero => "folder-open-symbolic",
        PickerActionId::LocateLibrary => "folder-open-symbolic",
        PickerActionId::ChooseLibrary => "accessories-dictionary-symbolic",
        PickerActionId::Reload => "view-refresh-symbolic",
        PickerActionId::LargerText => "zoom-in-symbolic",
        PickerActionId::SmallerText => "zoom-out-symbolic",
        PickerActionId::ResetTextSize => "zoom-original-symbolic",
        PickerActionId::Settings => "emblem-system-symbolic",
        PickerActionId::Actions => "view-more-symbolic",
        PickerActionId::KeyboardHelp => "input-keyboard-symbolic",
        PickerActionId::LargerPicker => "view-fullscreen-symbolic",
        PickerActionId::Copy => "edit-copy-symbolic",
        PickerActionId::DeliverBibliography => "view-list-bullet-symbolic",
        PickerActionId::Deliver => "edit-paste-symbolic",
        PickerActionId::ReferenceList => "view-list-bullet-symbolic",
        PickerActionId::ClearSearch => "edit-clear-symbolic",
        PickerActionId::SearchFromScreen => "edit-find-symbolic",
        PickerActionId::Practice => "help-about-symbolic",
        PickerActionId::FocusFooter => "go-bottom-symbolic",
        PickerActionId::AllowPaste => "security-high-symbolic",
        PickerActionId::AllowFileAccess => "folder-symbolic",
        PickerActionId::LookupOnline => "web-browser-symbolic",
        PickerActionId::EnableOnlineLookup => "web-browser-symbolic",
        PickerActionId::RetractionCheck => "dialog-warning-symbolic",
        PickerActionId::FindFreeCopy => "changes-allow-symbolic",
        PickerActionId::DeadLinkCheck => "insert-link-symbolic",
        PickerActionId::ArchiveLink => "document-save-symbolic",
        PickerActionId::SaveArchiveLink => "document-save-symbolic",
        PickerActionId::AddLookupBibtex => "list-add-symbolic",
        PickerActionId::AddLookupZotero => "list-add-symbolic",
        PickerActionId::UndoLookup => "edit-undo-symbolic",
        PickerActionId::CopyOnlineResult => "edit-copy-symbolic",
        PickerActionId::WordBibliography => "view-list-bullet-symbolic",
        PickerActionId::WordRefresh => "view-refresh-symbolic",
        PickerActionId::WordRestyle => "preferences-desktop-appearance-symbolic",
        PickerActionId::CitationDetails => "text-x-generic-symbolic",
        PickerActionId::SortRelevance => "view-sort-descending-symbolic",
        PickerActionId::SortYear => "x-office-calendar-symbolic",
        PickerActionId::SortDateAdded => "document-open-recent-symbolic",
        PickerActionId::AddReference => "list-add-symbolic",
        PickerActionId::CitedSinceOpening => "document-open-recent-symbolic",
        PickerActionId::KeepOpen => "view-pin-symbolic",
        PickerActionId::ResetPosition => "view-restore-symbolic",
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
