//! The language a shell speaks before its engine starts.
use ibis_core::contract::Language;
use std::path::Path;

/// On Windows and Linux the language chosen in Settings, else the best match
/// for the system's preferred languages, best first. The Mac's choice is
/// macOS's own, per app, under Language & Region.
pub fn for_shell<'a>(preferred: impl IntoIterator<Item = &'a str>) -> Language {
    let saved = if cfg!(target_os = "macos") {
        None
    } else {
        ibis_os::paths::settings_file().and_then(|file| saved_in(&file))
    };
    saved.unwrap_or_else(|| Language::negotiate(preferred))
}

/// The language a settings file chose, if it names one Ibis speaks. A file
/// that is missing, unreadable, not a regular file, over the engine's size
/// limit or says "system" or a language that rests chooses none.
pub fn saved_in(settings: &Path) -> Option<Language> {
    let bytes = ibis_os::paths::read_regular_bytes(settings).ok()?;
    let text = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(&bytes);
    let saved: serde_json::Value = serde_json::from_slice(text).ok()?;
    Language::from_tag(saved.get("interface_language")?.as_str()?).filter(|language| language.offered())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_choice_names_a_language_or_none() {
        let folder = std::env::temp_dir().join(format!("ibis-language-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings.json");
        for (written, expected) in [
            (
                r#"{"interface_language":"zh-Hans"}"#,
                Language::ChineseSimplified
                    .offered()
                    .then_some(Language::ChineseSimplified),
            ),
            (
                r#"{"interface_language":"ar"}"#,
                Language::Arabic.offered().then_some(Language::Arabic),
            ),
            (
                "\u{feff}{\"interface_language\":\"ar\"}",
                Language::Arabic.offered().then_some(Language::Arabic),
            ),
            (r#"{"interface_language":"en-US"}"#, Some(Language::English)),
            (r#"{"interface_language":"system"}"#, None),
            (r#"{"interface_language":"tlh"}"#, None),
            (r#"{"output":"apa"}"#, None),
            ("not json", None),
        ] {
            std::fs::write(&file, written).unwrap();
            assert_eq!(saved_in(&file), expected, "{written}");
        }
        assert_eq!(saved_in(&folder.join("missing.json")), None);
        assert_eq!(saved_in(&folder), None, "a folder is not a settings file");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
