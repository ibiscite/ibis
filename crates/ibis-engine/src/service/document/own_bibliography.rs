//! The `.bib` a manuscript names as its own: `\addbibresource{refs.bib}` or
//! `\bibliography{refs}` in LaTeX, `bibliography:` in Markdown front
//! matter, `#bibliography("refs.bib")` in Typst. Only a file that exists
//! beside the manuscript counts.

use std::path::{Path, PathBuf};

/// Manuscripts larger than this are not read for their bibliography.
const MAX_TEXT: u64 = 8 << 20;

/// The first existing `.bib` the manuscript at `document` names.
pub fn own_bibliography(document: &Path) -> Option<PathBuf> {
    let extension = document.extension()?.to_str()?.to_ascii_lowercase();
    if std::fs::metadata(document).ok()?.len() > MAX_TEXT {
        return None;
    }
    let text = std::fs::read_to_string(document).ok()?;
    let names = match extension.as_str() {
        "tex" => latex(&text),
        "md" | "qmd" | "rmd" => front_matter(&text),
        "typ" => typst(&text),
        _ => Vec::new(),
    };
    let folder = document.parent()?;
    names.into_iter().find_map(|name| {
        let name = name.trim();
        if name.is_empty() || name.contains("://") {
            return None;
        }
        let mut path = folder.join(name);
        if path.extension().is_none() {
            path.set_extension("bib");
        }
        (path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) && path.is_file()).then_some(path)
    })
}

/// Names in `\addbibresource[…]{…}` and `\bibliography{a,b}`, outside comments.
fn latex(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let line = line.split('%').next().unwrap_or_default();
        for command in ["\\addbibresource", "\\bibliography"] {
            for rest in line.split(command).skip(1) {
                // `\bibliographystyle` is another command.
                let rest = rest.trim_start();
                let rest = if let Some(options) = rest.strip_prefix('[') {
                    options.split_once(']').map_or("", |(_, rest)| rest)
                } else {
                    rest
                };
                if let Some(argument) = rest.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
                    names.extend(argument.0.split(',').map(str::to_owned));
                }
            }
        }
    }
    names
}

/// `bibliography: refs.bib` or a list under it, in leading `---` front matter.
fn front_matter(text: &str) -> Vec<String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let unquote = |value: &str| value.trim().trim_matches(['"', '\'']).to_owned();
    let mut names = Vec::new();
    let mut listing = false;
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            break;
        }
        if listing {
            if let Some(item) = line.trim_start().strip_prefix("- ") {
                names.push(unquote(item));
                continue;
            }
            listing = false;
        }
        if let Some(value) = line.strip_prefix("bibliography:") {
            let value = value.trim();
            if value.is_empty() {
                listing = true;
            } else if let Some(list) = value.strip_prefix('[').and_then(|list| list.strip_suffix(']')) {
                names.extend(list.split(',').map(unquote));
            } else {
                names.push(unquote(value));
            }
        }
    }
    names
}

/// The first string argument of `bibliography(…)`, outside `//` comments.
fn typst(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .flat_map(|line| line.split("bibliography(").skip(1))
        .filter_map(|rest| {
            let rest = rest.trim_start().strip_prefix('"')?;
            rest.split_once('"').map(|(name, _)| name.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_manuscript_kind_names_its_bibliography() {
        assert_eq!(
            latex("\\bibliographystyle{plain}\n% \\bibliography{old}\n\\bibliography{refs, more}\n"),
            ["refs", " more"]
        );
        assert_eq!(latex("\\addbibresource[datatype=bibtex]{thesis.bib}"), ["thesis.bib"]);
        assert_eq!(
            front_matter("---\ntitle: x\nbibliography: \"refs.bib\"\n---\n"),
            ["refs.bib"]
        );
        assert_eq!(
            front_matter("---\nbibliography:\n  - a.bib\n  - b.bib\n---\n"),
            ["a.bib", "b.bib"]
        );
        assert_eq!(
            front_matter("---\nbibliography: [a.bib, 'b.bib']\n---\n"),
            ["a.bib", "b.bib"]
        );
        assert!(front_matter("bibliography: refs.bib\n").is_empty());
        assert_eq!(
            typst("// #bibliography(\"old.bib\")\n#bibliography(\"refs.bib\", style: \"apa\")"),
            ["refs.bib"]
        );
    }

    #[test]
    fn only_an_existing_bib_beside_the_manuscript_counts() {
        let folder = tempfile::tempdir().unwrap();
        let draft = folder.path().join("draft.tex");
        std::fs::write(&draft, "\\bibliography{gone,refs}\n").unwrap();
        assert_eq!(own_bibliography(&draft), None);
        std::fs::write(folder.path().join("refs.bib"), "").unwrap();
        assert_eq!(own_bibliography(&draft), Some(folder.path().join("refs.bib")));
    }
}
