//! What `scripts/gen.mjs` reads: the engine's schemas, words and settings as JSON.
//! Never part of Ibis itself.
use ibis_core::contract::Language;
use ibis_core::contract::settings::PickerSize;
use ibis_core::destination::{OBSIDIAN_FLATPAK, OBSIDIAN_LINUX, OBSIDIAN_MACOS, OBSIDIAN_WINDOWS};
use ibis_engine::actions::ActionId;
use ibis_engine::settings::declaration::Platform;
use ibis_engine::{Method, ShellMethod, catalogue, picker, settings::declaration};
use std::{collections::BTreeMap, fs, path::Path};

type Written = Result<(), Box<dyn std::error::Error>>;

/// The public contract, kept in `fixtures/`.
pub fn write_schema(directory: &Path) -> Written {
    fs::write(
        directory.join("engine-contract.schema.json"),
        serde_json::to_string_pretty(&ibis_core::contract::schema())? + "\n",
    )?;
    Ok(())
}

/// What the three apps are built with.
pub fn write_native_inputs(directory: &Path) -> Written {
    let picker_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), picker::shell_words(language)))
        .collect();
    let settings: BTreeMap<_, _> = Platform::ALL
        .into_iter()
        .map(|platform| {
            let languages = Language::ALL
                .into_iter()
                .map(|language| {
                    declaration::compile(platform, language)
                        .map(|value| (language.tag(), serde_json::json!(value)))
                        .map_err(|error| format!("{error} for {} on {}", language.tag(), platform.id()))
                })
                .collect::<Result<BTreeMap<_, _>, _>>()?;
            Ok::<_, String>((platform.id(), languages))
        })
        .collect::<Result<_, _>>()?;
    fs::write(
        directory.join("picker-schema.json"),
        serde_json::to_vec(&ShellMethod::schemas())?,
    )?;
    fs::write(directory.join("picker-words.json"), serde_json::to_vec(&picker_words)?)?;
    fs::write(directory.join("action-ids.json"), serde_json::to_vec(ActionId::ALL)?)?;
    let mut handlers = BTreeMap::new();
    let mut public = BTreeMap::new();
    for method in Method::ALL {
        let name = method.as_str();
        if let Some(other) = handlers.insert(method.handler_id(), name) {
            return Err(format!("duplicate handler for {other} and {name}").into());
        }
        if ShellMethod::parse(name).is_some() {
            return Err(format!("shell method shadows {name}").into());
        }
        if public.insert(name, method.deadline().millis()).is_some() {
            return Err(format!("duplicate method {name}").into());
        }
    }
    fs::write(directory.join("public-deadlines.json"), serde_json::to_vec(&public)?)?;
    // GTK reads Fluent directly. Export the lookup results with the same
    // per-message English fallback GTK uses at runtime.
    let source = fluent_bundle::FluentResource::try_new(catalogue::SOURCE.to_owned())
        .map_err(|_| "the English catalogue must parse")?;
    let ids: Vec<_> = source
        .entries()
        .filter_map(|entry| match entry {
            fluent_syntax::ast::Entry::Message(message) => Some(message.id.name),
            _ => None,
        })
        .collect();
    let gtk_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| {
            let words: BTreeMap<_, _> = ids
                .iter()
                .filter_map(|&id| catalogue::text_in(language, id, None, &[]).map(|text| (id, text)))
                .collect();
            (language.tag(), words)
        })
        .collect();
    fs::write(directory.join("gtk-words.json"), serde_json::to_vec(&gtk_words)?)?;
    let directions: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), language.direction()))
        .collect();
    fs::write(directory.join("languages.json"), serde_json::to_vec(&directions)?)?;
    let system_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .filter(|language| language.offered())
        .map(|language| (language.tag(), picker::system_words(language)))
        .collect();
    fs::write(directory.join("system-words.json"), serde_json::to_vec(&system_words)?)?;
    let mut word_errors: BTreeMap<_, _> = picker::word_pane_words(Language::English)
        .words
        .into_iter()
        .filter_map(|(id, word)| match word {
            picker::PluginWord::Text(text) if id.starts_with("action") || id == "emptyLeft" => {
                Some((id, ibis_engine::catalogue::unmarked(&text)))
            }
            _ => None,
        })
        .collect();
    word_errors.extend(ibis_engine::libreoffice::writer_errors());
    fs::write(directory.join("word-errors.json"), serde_json::to_vec(&word_errors)?)?;
    let obsidian_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), picker::obsidian_words(language)))
        .collect();
    let scenes: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| {
            let mut pane = picker::word_pane_words(language);
            pane.words.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "locator"
                        | "locatorFor"
                        | "add"
                        | "insert"
                        | "searchLibrary"
                        | "references"
                        | "clearSearch"
                        | "untitled"
                        | "prefix"
                        | "suffix"
                )
            });
            (
                language.tag(),
                serde_json::json!({"words":pane.words, "picker":pane.picker}),
            )
        })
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
        serde_json::to_vec(
            &serde_json::json!({ "languages": obsidian_languages, "words": obsidian_words, "scenes": scenes }),
        )?,
    )?;
    fs::write(
        directory.join("obsidian-apps.json"),
        serde_json::to_vec(&BTreeMap::from([
            ("darwin", OBSIDIAN_MACOS.id),
            ("linux", OBSIDIAN_LINUX.id),
            ("flatpak", OBSIDIAN_FLATPAK.id),
            ("win32", OBSIDIAN_WINDOWS.id),
        ]))?,
    )?;
    let frames: BTreeMap<_, _> = Platform::ALL
        .into_iter()
        .map(|platform| {
            let sizes = [PickerSize::Compact, PickerSize::Standard, PickerSize::Large]
                .map(|size| (size, picker::layout::picker_frame(platform, size)));
            (platform.id(), sizes)
        })
        .collect();
    fs::write(
        directory.join("layout.json"),
        serde_json::to_vec(&serde_json::json!({
            "footer": picker::layout::PICKER_FOOTER,
            "frames": frames,
            "tokens": ibis_engine::picker::layout::TOKENS,
            "collapse": ibis_engine::picker::layout::COLLAPSE_ORDER,
        }))?,
    )?;
    let design: BTreeMap<_, _> = Platform::ALL
        .into_iter()
        .map(|platform| (platform.id(), ibis_engine::picker::design::roles(platform)))
        .collect();
    fs::write(directory.join("design.json"), serde_json::to_vec(&design)?)?;
    fs::write(
        directory.join("settings-schema.json"),
        serde_json::to_vec(&declaration::schema())?,
    )?;
    fs::write(
        directory.join("settings-declarations.json"),
        serde_json::to_vec(&settings)?,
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

/// Quick check has built the test programs already, so it writes from one of them.
#[test]
#[ignore = "run by node scripts/gen.mjs"]
fn write_all() -> Written {
    let folder = std::env::var_os("IBIS_GEN_DIR").ok_or("set IBIS_GEN_DIR")?;
    write_schema(folder.as_ref())?;
    write_native_inputs(folder.as_ref())
}
