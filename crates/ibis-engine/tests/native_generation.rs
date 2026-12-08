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
    Ok(())
}
