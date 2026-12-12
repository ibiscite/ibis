//! Inputs for the shell bindings, produced by `node scripts/gen.mjs`.
use ibis_core::contract::Language;
use ibis_engine::settings::declaration::Platform;
use ibis_engine::{ShellMethod, picker, settings::declaration};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[test]
#[ignore = "writes the shell inputs for gen.mjs"]
fn write_native_inputs() -> Result<(), Box<dyn std::error::Error>> {
    let directory = PathBuf::from(std::env::var_os("IBIS_GEN_DIR").ok_or("set IBIS_GEN_DIR")?);
    let picker_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), picker::shell_words(language)))
        .collect();
    let settings: BTreeMap<_, _> = Platform::ALL
        .into_iter()
        .map(|platform| {
            let languages: BTreeMap<_, _> = Language::ALL
                .into_iter()
                .map(|language| {
                    let settings = declaration::compile(platform, language)
                        .map(|value| serde_json::json!(value))
                        .unwrap_or_else(|error| panic!("{error} for {} on {}", language.tag(), platform.id()));
                    (language.tag(), settings)
                })
                .collect();
            (platform.id(), languages)
        })
        .collect();
    fs::write(
        directory.join("picker-schema.json"),
        serde_json::to_vec(&ShellMethod::schemas())?,
    )?;
    fs::write(directory.join("picker-words.json"), serde_json::to_vec(&picker_words)?)?;
    let directions: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), language.direction()))
        .collect();
    fs::write(directory.join("languages.json"), serde_json::to_vec(&directions)?)?;
    let system_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), picker::system_words(language)))
        .collect();
    fs::write(directory.join("system-words.json"), serde_json::to_vec(&system_words)?)?;
    let word_errors: BTreeMap<_, _> = picker::word_pane_words(Language::English)
        .words
        .into_iter()
        .filter_map(|(id, word)| match word {
            picker::PluginWord::Text(text) if id.starts_with("action") || id == "emptyLeft" => {
                Some((id, ibis_engine::catalogue::unmarked(&text)))
            }
            _ => None,
        })
        .collect();
    fs::write(directory.join("word-errors.json"), serde_json::to_vec(&word_errors)?)?;
    let obsidian_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), picker::obsidian_words(language)))
        .collect();
    // Obsidian's own language codes, matched here by the engine's negotiation,
    // so the plugin never negotiates on its own. A code that matches nothing
    // but English is left out, and the plugin falls back to English.
    let obsidian_languages: BTreeMap<_, _> = OBSIDIAN_LANGUAGES
        .into_iter()
        .map(|code| (code, Language::negotiate([code])))
        .filter(|(_, language)| *language != Language::default())
        .map(|(code, language)| (code, language.tag()))
        .collect();
    fs::write(
        directory.join("obsidian-words.json"),
        serde_json::to_vec(&serde_json::json!({ "languages": obsidian_languages, "words": obsidian_words }))?,
    )?;
    fs::write(
        directory.join("layout.json"),
        serde_json::to_vec(ibis_engine::picker::layout::TOKENS)?,
    )?;
    fs::write(
        directory.join("settings-schema.json"),
        serde_json::to_vec(&declaration::schema())?,
    )?;
    fs::write(
        directory.join("settings-declarations.json"),
        serde_json::to_vec(&settings)?,
    )?;
    let writer_errors: BTreeMap<_, _> = ibis_engine::catalogue::parity::variables(ibis_engine::catalogue::SOURCE)
        .into_iter()
        .filter_map(|(id, variables)| {
            let code = id.strip_prefix("cli-writer-")?;
            assert!(
                variables.is_empty(),
                "{id} needs values that the Writer runner cannot supply"
            );
            let text = ibis_engine::catalogue::text_in(Language::English, &id, None, &[])
                .unwrap_or_else(|| panic!("missing Writer diagnostic {id}"));
            Some((code.to_owned(), text))
        })
        .collect();
    fs::write(
        directory.join("writer-errors.json"),
        serde_json::to_vec(&writer_errors)?,
    )?;
    Ok(())
}

/// The language codes Obsidian's `getLanguage()` answers, from
/// <https://github.com/obsidianmd/obsidian-translations#existing-languages>.
const OBSIDIAN_LANGUAGES: [&str; 73] = [
    "en", "af", "am", "ar", "az", "be", "bg", "bn", "ca", "cs", "da", "de", "dv", "el", "en-GB", "eo", "es", "eu",
    "fa", "fi", "fr", "ga", "gl", "he", "hi", "hr", "hu", "id", "it", "ja", "ka", "kab", "km", "kn", "ko", "ky", "la",
    "lt", "lv", "ml", "ms", "nan-TW", "ne", "nl", "nn", "no", "oc", "or", "pl", "pt", "pt-BR", "ro", "ru", "sa", "si",
    "sk", "sl", "sq", "sr", "sv", "sw", "ta", "te", "th", "tl", "tr", "tt", "uk", "ur", "uz", "vi", "zh", "zh-TW",
];
