//! Inputs for the shell bindings, produced by `node scripts/gen.mjs`.
use ibis_engine::{PickerMethod, catalogue::Language, picker, settings::declaration};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[test]
#[ignore = "writes the shell inputs for gen.mjs"]
fn write_native_inputs() -> Result<(), Box<dyn std::error::Error>> {
    let directory = PathBuf::from(std::env::var_os("IBIS_GEN_DIR").expect("set IBIS_GEN_DIR"));
    let picker_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| (language.tag(), picker::shell_words(language)))
        .collect();
    let settings_words: BTreeMap<_, _> = Language::ALL
        .into_iter()
        .map(|language| {
            let words = declaration::words(language)
                .unwrap_or_else(|id| panic!("missing settings word {id} for {}", language.tag()));
            (language.tag(), words)
        })
        .collect();
    fs::write(
        directory.join("picker-schema.json"),
        serde_json::to_vec(&PickerMethod::schemas())?,
    )?;
    fs::write(directory.join("picker-words.json"), serde_json::to_vec(&picker_words)?)?;
    fs::write(
        directory.join("settings-pages.json"),
        serde_json::to_vec(&declaration::PAGES)?,
    )?;
    fs::write(
        directory.join("settings-words.json"),
        serde_json::to_vec(&settings_words)?,
    )?;
    Ok(())
}
