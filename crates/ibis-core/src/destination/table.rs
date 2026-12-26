//! Apps and websites Ibis knows. IDs are stored normalized (see
//! [`super::AppId::normalized`]); a test checks that, and that no app appears
//! twice. Add an app only with an ID taken from the app itself (its
//! `CFBundleIdentifier`, or its executable), and a site only by its site name.

use super::{CitationHost, OutputClass, PasteSafety, System};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct App {
    pub system: System,
    pub id: &'static str,
    /// For people reading the table; never shown as the user's data.
    pub name: &'static str,
    /// Known format kind and suggestion; `None` means the kind is unknown.
    pub output: Option<OutputClass>,
    pub safety: PasteSafety,
    /// A desktop endpoint for citations. Plain clipboard apps have none.
    pub citation_host: Option<CitationHost>,
    /// A web browser: the site in its front tab chooses the format, when
    /// Ibis can read it.
    pub browser: bool,
}

use OutputClass::{Formatted, Key};
use PasteSafety::{NonstandardShortcut, Normal, RemoteDesktop, Terminal, VirtualMachine};
use System::{Linux, Macos, Web, Windows};

const fn app(
    system: System,
    id: &'static str,
    name: &'static str,
    output: Option<OutputClass>,
    safety: PasteSafety,
) -> App {
    App {
        system,
        id,
        name,
        output,
        safety,
        browser: false,
        citation_host: None,
    }
}

const fn host(system: System, id: &'static str, host: CitationHost) -> App {
    let (name, output) = match host {
        CitationHost::Word => ("Microsoft Word", FORMATTED),
        CitationHost::Writer => ("LibreOffice", FORMATTED),
        CitationHost::Lyx => ("LyX", None),
    };
    App {
        citation_host: Some(host),
        ..app(system, id, name, output, Normal)
    }
}

/// A browser: formatted text unless the site in front says otherwise.
const fn browser(system: System, id: &'static str, name: &'static str) -> App {
    App {
        browser: true,
        ..app(system, id, name, FORMATTED, Normal)
    }
}

const PANDOC: Option<OutputClass> = Some(Key("pandoc"));
const BIBLATEX: Option<OutputClass> = Some(Key("autocite"));
const TYPST: Option<OutputClass> = Some(Key("typst"));
const WIKI_LINK: Option<OutputClass> = Some(Key("wiki-link"));
const FORMATTED: Option<OutputClass> = Some(Formatted);

pub const OBSIDIAN_MACOS: App = app(Macos, "md.obsidian", "Obsidian", PANDOC, Normal);
pub const OBSIDIAN_WINDOWS: App = app(Windows, "obsidian.exe", "Obsidian", PANDOC, Normal);
pub const OBSIDIAN_LINUX: App = app(Linux, "obsidian", "Obsidian", PANDOC, Normal);
pub const OBSIDIAN_FLATPAK: App = app(Linux, "md.obsidian.obsidian", "Obsidian", PANDOC, Normal);

pub const APPS: &[App] = &[
    // Browsers. These IDs identify an app, never its current document or page;
    // the site in front is read separately and reduced to its site name.
    browser(Macos, "com.apple.safari", "Safari"),
    browser(Macos, "com.google.chrome", "Chrome"),
    browser(Macos, "org.chromium.chromium", "Chromium"),
    browser(Macos, "org.mozilla.firefox", "Firefox"),
    browser(Macos, "com.microsoft.edgemac", "Edge"),
    browser(Macos, "com.brave.browser", "Brave"),
    browser(Macos, "com.vivaldi.vivaldi", "Vivaldi"),
    browser(Macos, "company.thebrowser.browser", "Arc"),
    browser(Macos, "com.operasoftware.opera", "Opera"),
    browser(Macos, "company.thebrowser.dia", "Dia"),
    browser(Macos, "ai.perplexity.comet", "Comet"),
    browser(Windows, "chrome.exe", "Chrome"),
    browser(Windows, "chromium.exe", "Chromium"),
    browser(Windows, "firefox.exe", "Firefox"),
    browser(Windows, "msedge.exe", "Edge"),
    browser(Windows, "brave.exe", "Brave"),
    browser(Windows, "vivaldi.exe", "Vivaldi"),
    browser(Windows, "opera.exe", "Opera"),
    // Websites inside a browser, by site name; a site holds its subdomains.
    app(Web, "overleaf.com", "Overleaf", BIBLATEX, Normal),
    app(Web, "typst.app", "Typst", TYPST, Normal),
    app(Web, "docs.google.com", "Google Docs", FORMATTED, Normal),
    app(Web, "mail.google.com", "Gmail", FORMATTED, Normal),
    app(Web, "outlook.office.com", "Outlook", FORMATTED, Normal),
    app(Web, "outlook.live.com", "Outlook", FORMATTED, Normal),
    app(Macos, "com.microsoft.vscode", "Visual Studio Code", PANDOC, Normal),
    app(
        Macos,
        "com.microsoft.vscodeinsiders",
        "Visual Studio Code Insiders",
        PANDOC,
        Normal,
    ),
    app(Macos, "com.visualstudio.code.oss", "Code OSS", PANDOC, Normal),
    app(Macos, "com.vscodium", "VSCodium", PANDOC, Normal),
    app(Macos, "com.todesktop.230313mzl4w4u92", "Cursor", PANDOC, Normal),
    app(Macos, "com.sublimetext.4", "Sublime Text", PANDOC, Normal),
    app(Macos, "dev.zed.zed", "Zed", PANDOC, Normal),
    app(Macos, "com.google.antigravity", "Antigravity", PANDOC, Normal),
    app(Macos, "com.barebones.bbedit", "BBEdit", PANDOC, Normal),
    app(Macos, "com.macromates.textmate", "TextMate", PANDOC, Normal),
    app(Windows, "code.exe", "Visual Studio Code", PANDOC, Normal),
    app(
        Windows,
        "code - insiders.exe",
        "Visual Studio Code Insiders",
        PANDOC,
        Normal,
    ),
    app(Windows, "vscodium.exe", "VSCodium", PANDOC, Normal),
    app(Windows, "cursor.exe", "Cursor", PANDOC, Normal),
    app(Windows, "sublime_text.exe", "Sublime Text", PANDOC, Normal),
    app(Windows, "notepad++.exe", "Notepad++", PANDOC, Normal),
    // Word processors and mail: formatted citations.
    host(Macos, "com.microsoft.word", CitationHost::Word),
    host(Windows, "winword.exe", CitationHost::Word),
    // Listed so Enter pastes into Notepad, as the native paste qualification
    // does; its kind is unknown, so it counts as documents.
    app(Windows, "notepad.exe", "Notepad", None, Normal),
    app(Macos, "com.apple.iwork.pages", "Pages", FORMATTED, Normal),
    app(Macos, "com.apple.iwork.keynote", "Keynote", FORMATTED, Normal),
    app(
        Macos,
        "com.microsoft.powerpoint",
        "Microsoft PowerPoint",
        FORMATTED,
        Normal,
    ),
    app(Macos, "com.microsoft.excel", "Microsoft Excel", FORMATTED, Normal),
    host(Macos, "org.libreoffice.script", CitationHost::Writer),
    host(Windows, "soffice.bin", CitationHost::Writer),
    host(Windows, "soffice.exe", CitationHost::Writer),
    // IDs already used by Zotero discovery and native launching. Delivery is
    // always Copy only; Enter finds and opens instead.
    app(Macos, "org.zotero.zotero", "Zotero", FORMATTED, Normal),
    app(Windows, "zotero.exe", "Zotero", FORMATTED, Normal),
    app(Macos, "com.apple.textedit", "TextEdit", FORMATTED, Normal),
    app(Macos, "com.microsoft.outlook", "Microsoft Outlook", FORMATTED, Normal),
    app(Windows, "outlook.exe", "Microsoft Outlook", FORMATTED, Normal),
    app(Macos, "com.apple.mail", "Mail", FORMATTED, Normal),
    app(
        Macos,
        "com.readdle.sparkdesktop-setapp",
        "Spark Mail",
        FORMATTED,
        Normal,
    ),
    // App metadata and on-device reports.
    app(Macos, "com.anthropic.claudefordesktop", "Claude", None, Normal),
    app(Macos, "com.openai.codex", "ChatGPT", None, Normal),
    app(Macos, "com.openai.chat", "ChatGPT Classic", None, Normal),
    app(Macos, "ai.perplexity.macv3", "Perplexity", None, Normal),
    // Chat apps: their kind is unknown, so they count as documents.
    app(Macos, "com.apple.mobilesms", "Messages", None, Normal),
    app(Macos, "com.microsoft.teams2", "Microsoft Teams", None, Normal),
    app(Macos, "com.hnc.discord", "Discord", None, Normal),
    app(Macos, "ru.keepcoder.telegram", "Telegram", None, Normal),
    app(Macos, "net.whatsapp.whatsapp", "WhatsApp", None, Normal),
    app(Macos, "com.apple.notes", "Notes", FORMATTED, Normal),
    app(Macos, "notion.id", "Notion", FORMATTED, Normal),
    app(Macos, "com.lukilabs.lukiapp", "Craft", FORMATTED, Normal),
    app(Macos, "com.microsoft.onenote.mac", "OneNote", FORMATTED, Normal),
    app(Macos, "com.apple.stickies", "Stickies", FORMATTED, Normal),
    app(Macos, "com.apple.freeform", "Freeform", FORMATTED, Normal),
    app(Macos, "com.gingerlabs.notability", "Notability", FORMATTED, Normal),
    app(Macos, "org.mozilla.thunderbird", "Thunderbird", FORMATTED, Normal),
    // Markdown writing apps: Pandoc citations.
    OBSIDIAN_MACOS,
    OBSIDIAN_WINDOWS,
    app(Macos, "abnerworks.typora", "Typora", PANDOC, Normal),
    app(Windows, "typora.exe", "Typora", PANDOC, Normal),
    app(Macos, "com.zettlr.app", "Zettlr", PANDOC, Normal),
    app(Windows, "zettlr.exe", "Zettlr", PANDOC, Normal),
    app(Macos, "pro.writer.mac", "iA Writer", PANDOC, Normal),
    app(Macos, "com.logseq.logseq", "Logseq", WIKI_LINK, Normal),
    // Ulysses' Setapp bundle identifies both builds in its own Info.plist.
    app(Macos, "com.soulmen.ulysses3", "Ulysses", PANDOC, Normal),
    app(Macos, "com.soulmen.ulysses-setapp", "Ulysses", PANDOC, Normal),
    // LyX: a real citation inset through its server pipe when that is on
    // (`ibis_engine::lyx`); pasted LaTeX would only be text.
    host(Macos, "org.lyx.lyx", CitationHost::Lyx),
    host(Windows, "lyx.exe", CitationHost::Lyx),
    // LaTeX editors: BibLaTeX citations.
    app(Macos, "texshop", "TeXShop", BIBLATEX, Normal),
    app(Windows, "texstudio.exe", "TeXstudio", BIBLATEX, Normal),
    app(Windows, "texworks.exe", "TeXworks", BIBLATEX, Normal),
    app(Windows, "winedt.exe", "WinEdt", BIBLATEX, Normal),
    // Sources are on pull request #2028: each app's own build files and Apple's
    // App Store record, never a guess.
    app(Macos, "texstudio", "TeXstudio", BIBLATEX, Normal),
    app(Macos, "com.vallettaventures.texpad", "Texifier", BIBLATEX, Normal),
    // R and Quarto writing: Pandoc citations.
    app(Macos, "com.rstudio.desktop", "RStudio", PANDOC, Normal),
    app(Windows, "rstudio.exe", "RStudio", PANDOC, Normal),
    app(Macos, "co.posit.positron", "Positron", PANDOC, Normal),
    app(Windows, "positron.exe", "Positron", PANDOC, Normal),
    // Linux: a Flatpak's ID as Flathub publishes it, or the program's file
    // name for a distribution or vendor package (desktop_focus.rs). On Linux
    // these choose only the format; the desktop decides pasting.
    browser(Linux, "org.mozilla.firefox", "Firefox"),
    browser(Linux, "firefox", "Firefox"),
    browser(Linux, "firefox-bin", "Firefox"),
    browser(Linux, "com.google.chrome", "Chrome"),
    browser(Linux, "chrome", "Chrome"),
    browser(Linux, "org.chromium.chromium", "Chromium"),
    browser(Linux, "chromium", "Chromium"),
    browser(Linux, "com.brave.browser", "Brave"),
    browser(Linux, "brave", "Brave"),
    browser(Linux, "com.microsoft.edge", "Edge"),
    browser(Linux, "msedge", "Edge"),
    browser(Linux, "com.vivaldi.vivaldi", "Vivaldi"),
    browser(Linux, "vivaldi-bin", "Vivaldi"),
    browser(Linux, "org.gnome.epiphany", "Web"),
    browser(Linux, "epiphany", "Web"),
    browser(Linux, "io.gitlab.librewolf-community", "LibreWolf"),
    browser(Linux, "librewolf", "LibreWolf"),
    browser(Linux, "app.zen_browser.zen", "Zen"),
    browser(Linux, "org.kde.falkon", "Falkon"),
    browser(Linux, "falkon", "Falkon"),
    browser(Linux, "konqueror", "Konqueror"),
    app(Linux, "com.visualstudio.code", "Visual Studio Code", PANDOC, Normal),
    app(Linux, "code", "Visual Studio Code", PANDOC, Normal),
    app(Linux, "com.vscodium.codium", "VSCodium", PANDOC, Normal),
    app(Linux, "codium", "VSCodium", PANDOC, Normal),
    app(Linux, "com.sublimetext.three", "Sublime Text", PANDOC, Normal),
    app(Linux, "sublime_text", "Sublime Text", PANDOC, Normal),
    app(Linux, "dev.zed.zed", "Zed", PANDOC, Normal),
    app(Linux, "zed-editor", "Zed", PANDOC, Normal),
    host(Linux, "org.libreoffice.libreoffice", CitationHost::Writer),
    host(Linux, "soffice.bin", CitationHost::Writer),
    host(Linux, "soffice", CitationHost::Writer),
    host(Linux, "libreoffice", CitationHost::Writer),
    host(Linux, "libreoffice-writer", CitationHost::Writer),
    app(Linux, "org.mozilla.thunderbird", "Thunderbird", FORMATTED, Normal),
    app(Linux, "thunderbird", "Thunderbird", FORMATTED, Normal),
    app(Linux, "thunderbird-bin", "Thunderbird", FORMATTED, Normal),
    app(Linux, "eu.betterbird.betterbird", "Betterbird", FORMATTED, Normal),
    app(Linux, "org.gnome.evolution", "Evolution", FORMATTED, Normal),
    app(Linux, "evolution", "Evolution", FORMATTED, Normal),
    app(Linux, "org.gnome.geary", "Geary", FORMATTED, Normal),
    app(Linux, "geary", "Geary", FORMATTED, Normal),
    app(Linux, "org.kde.kmail2", "KMail", FORMATTED, Normal),
    app(Linux, "kmail", "KMail", FORMATTED, Normal),
    app(Linux, "org.onlyoffice.desktopeditors", "ONLYOFFICE", FORMATTED, Normal),
    app(Linux, "desktopeditors", "ONLYOFFICE", FORMATTED, Normal),
    app(Linux, "abiword", "AbiWord", FORMATTED, Normal),
    app(Linux, "org.kde.calligrawords", "Calligra Words", FORMATTED, Normal),
    app(Linux, "calligrawords", "Calligra Words", FORMATTED, Normal),
    app(Linux, "org.zotero.zotero", "Zotero", FORMATTED, Normal),
    app(Linux, "zotero", "Zotero", FORMATTED, Normal),
    app(Linux, "zotero-bin", "Zotero", FORMATTED, Normal),
    OBSIDIAN_FLATPAK,
    OBSIDIAN_LINUX,
    app(Linux, "io.typora.typora", "Typora", PANDOC, Normal),
    app(Linux, "typora", "Typora", PANDOC, Normal),
    app(Linux, "com.zettlr.zettlr", "Zettlr", PANDOC, Normal),
    app(Linux, "zettlr", "Zettlr", PANDOC, Normal),
    app(Linux, "com.logseq.logseq", "Logseq", WIKI_LINK, Normal),
    app(Linux, "logseq", "Logseq", WIKI_LINK, Normal),
    host(Linux, "org.lyx.lyx", CitationHost::Lyx),
    host(Linux, "lyx", CitationHost::Lyx),
    app(Linux, "org.texstudio.texstudio", "TeXstudio", BIBLATEX, Normal),
    app(Linux, "texstudio", "TeXstudio", BIBLATEX, Normal),
    app(Linux, "net.xm1math.texmaker", "Texmaker", BIBLATEX, Normal),
    app(Linux, "texmaker", "Texmaker", BIBLATEX, Normal),
    app(Linux, "org.kde.kile", "Kile", BIBLATEX, Normal),
    app(Linux, "kile", "Kile", BIBLATEX, Normal),
    app(Linux, "org.tug.texworks", "TeXworks", BIBLATEX, Normal),
    app(Linux, "texworks", "TeXworks", BIBLATEX, Normal),
    // Setzer runs under Python, so only its Flatpak names it.
    app(Linux, "org.cvfosammmm.setzer", "Setzer", BIBLATEX, Normal),
    app(Linux, "rstudio", "RStudio", PANDOC, Normal),
    app(Linux, "positron", "Positron", PANDOC, Normal),
    // Linux terminals: Ctrl+V does not paste there, and a paste runs as input.
    app(Linux, "ptyxis", "Ptyxis", None, Terminal),
    app(Linux, "org.gnome.ptyxis", "Ptyxis", None, Terminal),
    app(Linux, "gnome-terminal-server", "GNOME Terminal", None, Terminal),
    app(Linux, "kgx", "Console", None, Terminal),
    app(Linux, "org.gnome.console", "Console", None, Terminal),
    app(Linux, "konsole", "Konsole", None, Terminal),
    app(Linux, "org.kde.konsole", "Konsole", None, Terminal),
    app(Linux, "xfce4-terminal", "Xfce Terminal", None, Terminal),
    app(Linux, "tilix", "Tilix", None, Terminal),
    app(Linux, "com.gexperts.tilix", "Tilix", None, Terminal),
    app(Linux, "terminator", "Terminator", None, Terminal),
    app(Linux, "xterm", "XTerm", None, Terminal),
    app(Linux, "kitty", "kitty", None, Terminal),
    app(Linux, "alacritty", "Alacritty", None, Terminal),
    app(Linux, "wezterm-gui", "WezTerm", None, Terminal),
    app(Linux, "org.wezfurlong.wezterm", "WezTerm", None, Terminal),
    app(Linux, "foot", "foot", None, Terminal),
    app(Linux, "ghostty", "Ghostty", None, Terminal),
    app(Linux, "com.mitchellh.ghostty", "Ghostty", None, Terminal),
    // Terminals: a paste runs as typed input.
    app(Macos, "com.apple.terminal", "Terminal", None, Terminal),
    app(Macos, "com.googlecode.iterm2", "iTerm2", None, Terminal),
    app(Macos, "net.kovidgoyal.kitty", "kitty", None, Terminal),
    app(Macos, "com.github.wez.wezterm", "WezTerm", None, Terminal),
    app(Macos, "org.alacritty", "Alacritty", None, Terminal),
    app(Macos, "com.superlogical.rex", "Rex", None, Terminal),
    app(Macos, "dev.warp.warp-stable", "Warp", None, Terminal),
    app(Macos, "com.mitchellh.ghostty", "Ghostty", None, Terminal),
    app(Macos, "co.zeit.hyper", "Hyper", None, Terminal),
    app(Macos, "org.tabby", "Tabby", None, Terminal),
    app(Macos, "com.termius-dmg.mac", "Termius", None, Terminal),
    app(Windows, "windowsterminal.exe", "Windows Terminal", None, Terminal),
    app(Windows, "cmd.exe", "Command Prompt", None, Terminal),
    app(Windows, "conhost.exe", "Console Window Host", None, Terminal),
    app(Windows, "powershell.exe", "Windows PowerShell", None, Terminal),
    app(Windows, "pwsh.exe", "PowerShell", None, Terminal),
    app(Windows, "wezterm-gui.exe", "WezTerm", None, Terminal),
    app(Windows, "alacritty.exe", "Alacritty", None, Terminal),
    app(Windows, "mintty.exe", "mintty", None, Terminal),
    app(Windows, "putty.exe", "PuTTY", None, Terminal),
    // Their default Ctrl+V does not paste the clipboard.
    app(Windows, "emacs.exe", "Emacs", None, NonstandardShortcut),
    app(Windows, "gvim.exe", "gVim", None, NonstandardShortcut),
    app(Macos, "com.neovide.neovide", "Neovide", None, NonstandardShortcut),
    app(Windows, "neovide.exe", "Neovide", None, NonstandardShortcut),
    // Remote desktops: keystrokes reach another computer.
    app(Macos, "com.microsoft.rdc.macos", "Windows App", None, RemoteDesktop),
    app(Macos, "com.teamviewer.teamviewer", "TeamViewer", None, RemoteDesktop),
    app(Macos, "com.realvnc.vncviewer", "VNC Viewer", None, RemoteDesktop),
    app(Macos, "com.apple.screensharing", "Screen Sharing", None, RemoteDesktop),
    app(Macos, "com.philandro.anydesk", "AnyDesk", None, RemoteDesktop),
    app(Macos, "tv.parsec.www", "Parsec", None, RemoteDesktop),
    app(Macos, "com.p5sys.jump.mac.viewer", "Jump Desktop", None, RemoteDesktop),
    app(
        Macos,
        "com.p5sys.jump.mac.viewer.web",
        "Jump Desktop",
        None,
        RemoteDesktop,
    ),
    app(Macos, "com.nomachine.nxdock", "NoMachine", None, RemoteDesktop),
    app(Macos, "com.omnissa.horizon.client.mac", "Horizon", None, RemoteDesktop),
    app(
        Macos,
        "com.citrix.receiver.icaviewer.mac",
        "Citrix Viewer",
        None,
        RemoteDesktop,
    ),
    app(Windows, "mstsc.exe", "Remote Desktop Connection", None, RemoteDesktop),
    app(Windows, "msrdc.exe", "Remote Desktop", None, RemoteDesktop),
    app(Windows, "teamviewer.exe", "TeamViewer", None, RemoteDesktop),
    app(Windows, "vncviewer.exe", "VNC Viewer", None, RemoteDesktop),
    app(Windows, "anydesk.exe", "AnyDesk", None, RemoteDesktop),
    app(Windows, "wfica32.exe", "Citrix Workspace", None, RemoteDesktop),
    app(Windows, "parsecd.exe", "Parsec", None, RemoteDesktop),
    app(Windows, "nxplayer.exe", "NoMachine", None, RemoteDesktop),
    app(Windows, "nxplayer.bin", "NoMachine", None, RemoteDesktop),
    app(Windows, "vmware-view.exe", "Horizon", None, RemoteDesktop),
    // Virtual machines: keystrokes reach a guest system.
    app(
        Macos,
        "com.parallels.desktop.console",
        "Parallels Desktop",
        None,
        VirtualMachine,
    ),
    app(Macos, "com.vmware.fusion", "VMware Fusion", None, VirtualMachine),
    app(Macos, "com.utmapp.utm", "UTM", None, VirtualMachine),
    app(
        Macos,
        "org.virtualbox.app.virtualboxvm",
        "VirtualBox",
        None,
        VirtualMachine,
    ),
    app(Windows, "vmware.exe", "VMware Workstation", None, VirtualMachine),
    app(Windows, "vmconnect.exe", "Hyper-V", None, VirtualMachine),
    app(Windows, "virtualboxvm.exe", "VirtualBox", None, VirtualMachine),
];
