use super::*;

fn mac(id: &str) -> AppId {
    AppId {
        system: System::Macos,
        id: id.into(),
    }
}

fn windows(id: &str) -> AppId {
    AppId {
        system: System::Windows,
        id: id.into(),
    }
}

fn target(app: AppId) -> Target {
    Target {
        system: app.system,
        app: Some(app),
        secure_field: false,
        elevated: false,
    }
}

const ON: PastePermission = PastePermission {
    enabled: true,
    granted: true,
    app: None,
};

#[test]
fn an_unrecognised_app_still_copies_in_a_secure_field_or_elevated() {
    let mut secure = target(mac("org.example.remote"));
    secure.secure_field = true;
    assert_eq!(decide(&secure, ON), Decision::Copy(CopyReason::SecureField));
    let mut elevated = target(windows("unknown-viewer.exe"));
    elevated.elevated = true;
    assert_eq!(decide(&elevated, ON), Decision::Copy(CopyReason::ElevatedApp));
}

#[test]
fn a_title_gives_only_the_kind_of_the_file_it_names() {
    use crate::contract::TextKind::{Latex, Markdown, Quarto, Typst};
    for (title, kind) in [
        ("draft.tex - Thesis - Visual Studio Code", Some(Latex)),
        ("● My long draft.TEX — Thesis", Some(Latex)),
        ("*C:\\Papers\\draft.Rnw - Notepad++", Some(Latex)),
        ("~/papers/notes.md • (papers) - Sublime Text", Some(Markdown)),
        ("Report.Rmd* - RStudio", Some(Markdown)),
        ("Thesis — chapter.typ", Some(Typst)),
        ("book.qmd - Positron", Some(Quarto)),
        ("draft.tex ↔ draft.tex (Working Tree)", Some(Latex)),
        ("draft.tex ↔ notes.md", None),
        ("main.rs - ibis - Visual Studio Code", None),
        ("Welcome - Visual Studio Code", None),
        (".tex", None),
        ("", None),
    ] {
        assert_eq!(text_in_title(title), kind, "{title}");
    }
}
