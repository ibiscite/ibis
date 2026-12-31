//! The add-on as Google's script editor takes it: three files, with every
//! module the sidebar needs in one page and the words of one language. They
//! come from this binary, so the sidebar and the listener are one version.
use ibis_core::contract::Language;
use serde_json::json;

const SIDEBAR: &str = include_str!("../../../../../plugins/google-docs/sidebar.html");
pub(super) const MARK: &str = include_str!("../../../../../brand/exports/ibis-mark.svg");
const SERVER: &str = include_str!("../../../../../plugins/google-docs/Code.js");
const MANIFEST: &str = include_str!("../../../../../plugins/google-docs/appsscript.json");
/// In the order they use each other. Each has only named exports.
const MODULES: [&str; 5] = [
    include_str!("../../../../../plugins/word/deadlines.generated.mjs"),
    include_str!("../../../../../plugins/word/client.mjs"),
    include_str!("../../../../../plugins/word/session.mjs"),
    include_str!("../../../../../plugins/google-docs/gdocs.mjs"),
    include_str!("../../../../../plugins/google-docs/sidebar.mjs"),
];

/// The frame lives on the local origin. Its script and library rows never
/// enter the Apps Script file shared with the document's other editors.
pub(super) fn scene(language: Language) -> String {
    let words = ibis_engine::picker::google_docs_words(language);
    let mut script = format!("const catalogue = {};\n", inline(&json!(words)));
    for module in [
        MODULES[0],
        include_str!("../../../../../plugins/word/scene.mjs"),
        include_str!("../../../../../plugins/google-docs/frame.mjs"),
    ] {
        script.push_str(&browser(module));
    }
    script
}

/// What each file is called in the editor, and what goes in it.
pub(super) fn files(language: Language) -> [(&'static str, String); 3] {
    let catalogue = ibis_engine::picker::google_docs_words(language);
    let mut script = format!(
        "const catalogue = {};\nconst english = catalogue.words;\n",
        inline(&json!(catalogue))
    );
    for module in MODULES {
        script.push_str(&browser(module));
    }
    let words = json!({
        "app": ibis_engine::catalogue::say(language, "picker-native-app", &[]),
        "open": ibis_engine::catalogue::say(language, "google-docs-open-sidebar", &[]),
    });
    [
        ("Code.gs", format!("const ibisWords_ = {};\n{SERVER}", inline(&words))),
        (
            "sidebar.html",
            SIDEBAR
                .replace("<!-- ibis-mark -->", MARK)
                .replace("/* ibis */", &script),
        ),
        ("appsscript.json", MANIFEST.to_owned()),
    ]
}

/// JSON that can't end the script element it stands in.
fn inline(value: &serde_json::Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

/// One module without its imports and exports, and without what only a
/// command line uses.
fn browser(module: &str) -> String {
    let module = match (
        module.find("/** Ask `ibis call fields`"),
        module.find("export async function wordSource("),
    ) {
        (Some(from), Some(to)) if from < to => format!("{}{}", &module[..from], &module[to..]),
        _ => module.to_owned(),
    };
    // Each module keeps its own names and gives the page only what it exports.
    let mut text = String::with_capacity(module.len());
    let mut exports = Vec::new();
    for line in module.lines().filter(|line| !line.starts_with("import ")) {
        let exported = line.strip_prefix("export ");
        if let Some(line) = exported {
            let name = line
                .trim_start_matches("async ")
                .split_once(' ')
                .map_or("", |(_, name)| name);
            exports.push(
                name.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()
                    .unwrap_or_default(),
            );
        }
        text.push_str(exported.unwrap_or(line));
        text.push('\n');
    }
    let exports = exports.join(", ");
    format!("const {{ {exports} }} = (() => {{\n{text}return {{ {exports} }};\n}})();\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_sidebar_is_one_page_with_every_label_in_each_language() {
        for language in Language::ALL {
            let pane = ibis_engine::picker::google_docs_words(language);
            for (source, marker) in [(SIDEBAR, "data-word=\""), (MODULES[MODULES.len() - 1], "words.")] {
                for rest in source.split(marker).skip(1) {
                    let key = rest.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap();
                    assert!(pane.words.contains_key(key), "{language:?}: {key}");
                }
            }
            let [(_, server), (_, page), _] = files(language);
            assert!(server.starts_with("const ibisWords_ = {\"app\":"));
            for left in ["\nimport ", "\nexport ", "node:", "/* ibis */"] {
                assert!(!page.contains(left), "{left}");
            }
            assert_eq!(page.matches("</script>").count(), 1);
        }
    }
}
