//! Where a citation goes: the output for the app the picker was opened from,
//! or the website in front in it when that app is a browser, and whether
//! pasting into that app is safe.
//!
//! Both are pure decisions on data the platform layer captures, so the app,
//! the command line and agents agree (docs/architecture.md, "Pasting into the
//! previous app"). Every refusal still leaves the citation on the clipboard,
//! with a [`CopyReason`] the engine words for people.

mod site;
mod table;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::contract::TextKind;
use crate::contract::citation::OutputSpec;

pub use site::site;
pub use table::{APPS, App, OBSIDIAN_FLATPAK, OBSIDIAN_LINUX, OBSIDIAN_MACOS, OBSIDIAN_WINDOWS};

/// How long after Return, in milliseconds, Ibis may still put a citation into an
/// app that does not check where the person is. Later, it copies.
pub const PASTE_DEADLINE_MS: u64 = 1_500;

/// Where an app ID belongs: the operating system it runs on, or the web for
/// a website inside a browser, whose ID is only its site name (see [`site`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(rename = "AppSystem")]
pub enum System {
    Macos,
    Windows,
    Linux,
    /// A website, such as `overleaf.com`: never a path, query or full address.
    /// It only chooses a format; pasting is always decided for the browser.
    Web,
}

/// An app as the platform names it: a bundle ID on macOS, an executable name
/// on Windows, a site name on the web. Never a window title, document name or
/// web address.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AppId {
    pub system: System,
    pub id: String,
}

impl AppId {
    /// The form the table uses: bundle IDs compare without case, as macOS
    /// does; a Windows executable is its lower-case file name, whatever path
    /// the platform reported; a site is its listed site name, or nothing when
    /// the ID is not one, so no unlisted host, path or query is kept or compared.
    pub fn normalized(&self) -> String {
        match self.system {
            System::Web => site::name(&self.id).unwrap_or_default(),
            System::Windows => self
                .id
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase(),
            System::Macos | System::Linux => self.id.to_ascii_lowercase(),
        }
    }

    /// The app an ID names when no platform layer captured it, as when a
    /// person or an agent types one: the system whose table knows the ID,
    /// `running` first, so a Windows executable reads the same on a Mac. An
    /// ID no table knows stays on `running`.
    pub fn named(id: &str, running: System) -> Self {
        let on = |system| Self {
            system,
            id: id.to_owned(),
        };
        [running, System::Macos, System::Windows, System::Web]
            .into_iter()
            .map(on)
            .find(|app| lookup(app).is_some())
            .unwrap_or_else(|| on(running))
    }
}

/// What kind of citation an app wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputClass {
    /// Word processors and mail: the formatted citation in the default style.
    Formatted,
    /// A citation key syntax the app's documents use.
    Key(&'static str),
}

/// How safe it is to type into an app for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteSafety {
    Normal,
    /// A paste runs as typed input in a shell.
    Terminal,
    /// Keystrokes go to another computer, whose clipboard may differ.
    RemoteDesktop,
    /// Keystrokes go to a guest system, whose clipboard may differ.
    VirtualMachine,
    /// The normal platform paste key has another meaning in this editor.
    NonstandardShortcut,
}

/// A deliberate delivery choice for one captured app, independent of its format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AppPaste {
    Paste,
    CopyOnly,
}

/// The app the picker was opened from, as captured before the panel showed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub system: System,
    /// `None` when capture failed or no app was in front.
    pub app: Option<AppId>,
    /// The focused field is known to be a password field, for example from
    /// Windows UI Automation `IsPassword`. A system-wide secure-input flag
    /// cannot establish this and uses a separate copy reason.
    #[serde(default)]
    pub secure_field: bool,
    /// The app runs with more rights than Ibis (Windows integrity level), so
    /// the system would drop the keystrokes.
    #[serde(default)]
    pub elevated: bool,
}

/// What the user and the system allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PastePermission {
    /// The "paste into the app" switch (on by default).
    pub enabled: bool,
    /// The system lets Ibis send the paste keystroke (macOS PostEvent).
    pub granted: bool,
    /// Explicit app approval or refusal. A format choice never supplies this.
    pub app: Option<AppPaste>,
}

/// Why a citation was copied instead of pasted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum CopyReason {
    PasteOff,
    UnsupportedSystem,
    NoTarget,
    CopyOnly,
    TargetChanged,
    ClipboardChanged,
    PasteExpired,
    SecureField,
    /// System-wide secure typing is enabled, possibly by another app.
    SecureInput,
    /// The final paste check was unavailable or could not finish in time.
    PasteUnavailable,
    ElevatedApp,
    Terminal,
    RemoteDesktop,
    VirtualMachine,
    NonstandardShortcut,
    NoPermission,
    /// macOS Accessibility trust is required for the identity-only focus proof.
    AccessibilityRequired,
    /// A paste would replace selected text the search never showed.
    SelectionNotShown,
    /// A changed citation replaces only the old citation, selected.
    CitationNotSelected,
    /// A durable claim could already have sent paste for this Return.
    PriorPaste,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "action", content = "reason", rename_all = "kebab-case")]
pub enum Decision {
    Paste,
    Copy(CopyReason),
}

/// The table entry for an app, if Ibis knows it. A site's entry also holds
/// its subdomains, so `eu.overleaf.com` is Overleaf.
pub fn lookup(app: &AppId) -> Option<&'static App> {
    let id = app.normalized();
    if app.system == System::Web {
        return site::row(&id);
    }
    APPS.iter().find(|entry| entry.system == app.system && entry.id == id)
}

/// Direct desktop writes are only available on declared host identities.
/// A website or clipboard format never grants editor access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CitationHost {
    Word,
    Writer,
    Lyx,
}

pub fn citation_host(app: &AppId) -> Option<CitationHost> {
    lookup(app)?.citation_host
}

pub fn takes_word_fields(app: &AppId) -> bool {
    citation_host(app) == Some(CitationHost::Word)
}

/// Why an app known to be unsafe to paste into only gets a copy: a
/// terminal, remote screen, virtual machine or app whose Ctrl+V does not
/// paste. Used where the desktop, not Ibis, otherwise decides pasting.
pub fn paste_hazard(app: &AppId) -> Option<CopyReason> {
    match lookup(app)?.safety {
        PasteSafety::Terminal => Some(CopyReason::Terminal),
        PasteSafety::RemoteDesktop => Some(CopyReason::RemoteDesktop),
        PasteSafety::VirtualMachine => Some(CopyReason::VirtualMachine),
        PasteSafety::NonstandardShortcut => Some(CopyReason::NonstandardShortcut),
        PasteSafety::Normal => None,
    }
}

/// A browser, whose front tab's site may choose the format.
pub fn is_browser(app: &AppId) -> bool {
    lookup(app).is_some_and(|entry| entry.browser)
}

/// Whether `app` edits any kind of text, so its window's title says which.
/// A shell asks this before it reads a title, and reads no other app's.
pub fn edits_any_text(app: &AppId) -> bool {
    lookup(app).is_some_and(|entry| entry.any_text)
}

/// The kind of text a window title names by a file's ending, such as
/// `draft.tex - Thesis - Visual Studio Code`. Nothing when it names no such
/// file, or files of two kinds. Only this leaves the read, never the title.
pub fn text_in_title(title: &str) -> Option<TextKind> {
    let named = title
        .split(|c: char| c.is_whitespace() || "()[]{}<>\"'“”‘’,;:|".contains(c))
        .filter_map(|word| {
            // Notepad++ and others mark unsaved changes beside the name.
            let (name, ending) = word.trim_end_matches(['*', '•', '●', '…']).rsplit_once('.')?;
            if name.is_empty() {
                return None;
            }
            // R's Sweave and knitr documents are LaTeX.
            if ending.eq_ignore_ascii_case("rnw") {
                return Some(TextKind::Latex);
            }
            TextKind::of(std::path::Path::new(word.trim_end_matches(['*', '•', '●', '…'])))
        });
    let mut kinds = named;
    let first = kinds.next()?;
    kinds.all(|kind| kind == first).then_some(first)
}

/// The app ID of a Linux process that is not a Flatpak, from its program's
/// file name and its arguments (`/proc/PID/exe` and `cmdline`), or nothing
/// when the program names no app.
///
/// Nix runs most programs through wrappers, so the program is often
/// `.thunderbird-wrapped`; the name inside is the app's. An Electron app
/// Nix builds runs as `electron` with the app's own folder as an argument,
/// such as `/nix/store/…-obsidian-1.9/share/obsidian/app.asar`.
pub fn linux_program(program: &str, arguments: &[String]) -> Option<String> {
    let mut name = program.trim_end_matches(" (deleted)");
    while let Some(inner) = name.strip_prefix('.').and_then(|inner| inner.strip_suffix("-wrapped")) {
        name = inner;
    }
    if name.starts_with("electron") {
        return arguments.iter().skip(1).find_map(|argument| electron_app(argument));
    }
    (!name.is_empty() && !names_no_app(name)).then(|| name.to_owned())
}

/// The app an Electron argument's folder names: the folder after `share`
/// in a package (`share/obsidian/app.asar`, `share/logseq/resources/app`),
/// or the one holding `resources` in a vendor's own folder.
fn electron_app(argument: &str) -> Option<String> {
    if !argument.starts_with('/') || !(argument.ends_with(".asar") || argument.ends_with("/resources/app")) {
        return None;
    }
    let parts: Vec<&str> = argument.split('/').filter(|part| !part.is_empty()).collect();
    let after_share = parts.windows(2).find(|pair| pair[0] == "share").map(|pair| pair[1]);
    let before_resources = parts.windows(2).find(|pair| pair[1] == "resources").map(|pair| pair[0]);
    after_share
        .or(before_resources)
        .filter(|name| !name.ends_with(".asar") && !names_no_app(name))
        .map(str::to_ascii_lowercase)
}

/// Programs that name no app: an interpreter, a sandbox or bus proxy, a
/// compatibility layer, or the desktop itself (a shell or window manager
/// holding focus).
fn names_no_app(program: &str) -> bool {
    const HOSTS: &[&str] = &[
        "bash",
        "bwrap",
        "dash",
        "dotnet",
        "gjs",
        "gjs-console",
        "java",
        "mono",
        "node",
        "perl",
        "ruby",
        "sh",
        "wine",
        "wine64",
        "wine-preloader",
        "wine64-preloader",
        "xdg-dbus-proxy",
        "zsh",
        "gnome-shell",
        "kwin_wayland",
        "kwin_x11",
        "marco",
        "metacity",
        "muffin",
        "mutter",
        "openbox",
        "plasmashell",
        "xfdesktop",
        "xfwm4",
    ];
    HOSTS.contains(&program)
        || ["python", "electron", "qemu"]
            .iter()
            .any(|host| program.starts_with(host))
}

/// Zotero has nowhere to paste a citation, so Return copies it there, including
/// when an older app rule approved automatic paste.
pub fn finds_in_app(app: &AppId) -> bool {
    matches!(
        (app.system, app.normalized().as_str()),
        (System::Macos, "org.zotero.zotero")
            | (System::Windows, "zotero.exe")
            // The zotero.org download runs `zotero-bin`; Flathub names the app by its ID.
            | (System::Linux, "zotero" | "zotero-bin" | "zotero.desktop" | "org.zotero.zotero")
    )
}

/// Paste, or copy with the reason. Checks run from the user's own choice to
/// what the target app is; the first that applies wins.
pub fn decide(target: &Target, permission: PastePermission) -> Decision {
    let reason = if !permission.enabled {
        CopyReason::PasteOff
    } else if target.system == System::Linux {
        CopyReason::UnsupportedSystem
    } else if target.system == System::Web || target.app.as_ref().is_none_or(|app| app.system != target.system) {
        CopyReason::NoTarget
    } else if target.secure_field {
        CopyReason::SecureField
    } else if target.elevated {
        CopyReason::ElevatedApp
    } else if target.app.as_ref().is_some_and(finds_in_app) {
        CopyReason::CopyOnly
    } else {
        match target.app.as_ref().and_then(paste_hazard) {
            Some(reason) => reason,
            None if permission.app == Some(AppPaste::CopyOnly) => CopyReason::CopyOnly,
            None if !permission.granted => CopyReason::NoPermission,
            None => return Decision::Paste,
        }
    };
    Decision::Copy(reason)
}

/// Which level chose a citation's format; the engine decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FormatFrom {
    /// The format an editor asked for when opening the picker.
    Editor,
    /// The project chosen for this app (its id stays `writing`).
    Writing,
    /// The format this app, or this website in a browser, was given when
    /// the person changed it there.
    App,
    /// The file in front, in an editor for any kind of text.
    File,
    /// Your format for this kind of app.
    Yours,
    /// Nothing was chosen; the format suits the kind of app. The first
    /// paste with it says so, once.
    Suggestion,
}

/// The kinds of app a format is chosen for. People never see the word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FormatKind {
    /// Formatted text: word processors, mail, browsers and websites Ibis does
    /// not list, unknown apps.
    Documents,
    /// Citation keys: Markdown, LaTeX and Typst apps and code editors.
    Keys,
}

/// The writing that chose a format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WritingName {
    pub id: String,
    pub name: String,
}

/// The format a citation for one app uses, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatChoice {
    /// The output written.
    pub output: OutputSpec,
    /// Its id in the engine's `outputs` list, when it is listed there.
    pub id: Option<String>,
    pub from: FormatFrom,
    pub kind: FormatKind,
    pub writing: Option<WritingName>,
}

/// What Ibis does for a named app: the format the engine chose for it from
/// the person's settings, and whether it pastes, with pasting on and
/// permitted, as they are by default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Destination {
    #[serde(deserialize_with = "crate::contract::response::additive")]
    pub app: AppId,
    /// The app's name, when Ibis knows it.
    pub name: Option<String>,
    #[serde(deserialize_with = "crate::contract::response::additive")]
    pub output: OutputSpec,
    /// Which level chose `output`.
    pub from: FormatFrom,
    /// The project that chose it, when one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writing: Option<WritingName>,
    pub delivery: Decision,
}

/// The destination for an app ID, with the format the engine chose for it.
pub fn destination(id: &str, running: System, choose: impl FnOnce(&AppId) -> FormatChoice) -> Destination {
    let app = AppId::named(id, running);
    let format = choose(&app);
    let entry = lookup(&app);
    let delivery = decide(
        &Target {
            system: app.system,
            app: Some(app.clone()),
            secure_field: false,
            elevated: false,
        },
        PastePermission {
            enabled: true,
            granted: true,
            app: None,
        },
    );
    Destination {
        output: format.output,
        from: format.from,
        writing: format.writing,
        name: entry.map(|entry| entry.name.to_owned()),
        delivery,
        app,
    }
}

#[cfg(test)]
mod tests;
