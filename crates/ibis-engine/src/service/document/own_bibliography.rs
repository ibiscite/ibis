//! The `.bib` a manuscript names as its own: `\addbibresource{refs.bib}` or
//! `\bibliography{refs}` in LaTeX, `bibliography:` in Markdown front
//! matter, `#bibliography("refs.bib")` in Typst. Paths are relative to the manuscript.
//! The app also needs the names of files it could not open.

use ibis_core::contract::TextKind;
use std::path::{Path, PathBuf};

/// Manuscripts larger than this are not read for their bibliography.
const MAX_TEXT: u64 = 8 << 20;

/// The `.bib` files the manuscript at `document` names, also those that don't exist:
/// a check without one of them would call its references missing.
pub fn own_bibliography(document: &Path) -> Vec<PathBuf> {
    read_names(document).unwrap_or_default()
}

pub(crate) struct Bibliography {
    pub engine: Option<crate::Engine>,
    pub first: Option<PathBuf>,
    pub failed: Vec<PathBuf>,
}

impl crate::Engine {
    /// Exporting or sharing still needs the whole bibliography.
    pub(crate) fn own_bibliography_engine(
        &self,
        document: &Path,
        cancel: &crate::Cancellation,
    ) -> Result<Bibliography, ibis_core::contract::EngineError> {
        let mut opened = self.bibliography_for_check(document, cancel)?;
        if !opened.failed.is_empty() {
            opened.engine = None;
        }
        Ok(opened)
    }

    /// Keep the open library intact and name every failed file to the window.
    pub(super) fn bibliography_for_check(
        &self,
        document: &Path,
        cancel: &crate::Cancellation,
    ) -> Result<Bibliography, ibis_core::contract::EngineError> {
        let files = read_names(document).unwrap_or_default();
        if files.is_empty() {
            return Ok(Bibliography {
                engine: None,
                first: None,
                failed: Vec::new(),
            });
        }
        let engine = self.isolated()?;
        let first = files.first().cloned();
        let mut failed = Vec::new();
        for file in files {
            cancel.check()?;
            if !file.is_file() || engine.open_file(&file, cancel).is_err() {
                cancel.check()?;
                failed.push(file);
            }
        }
        Ok(Bibliography {
            // Empty when none of them opened: the open library never stands in for them.
            engine: Some(engine),
            // An absent file could already have the proposed addition.
            first: first.filter(|_| failed.is_empty()),
            failed,
        })
    }
}

fn read_names(document: &Path) -> Option<Vec<PathBuf>> {
    let kind = TextKind::of(document)?;
    if std::fs::metadata(document).ok()?.len() > MAX_TEXT {
        return None;
    }
    let text = std::fs::read_to_string(document).ok()?;
    Some(named(kind, &text, document.parent()?))
}

/// Resolve the names as written. Never probe a path supplied by an AI app.
pub(super) fn named(kind: TextKind, text: &str, folder: &Path) -> Vec<PathBuf> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let names = match kind {
        TextKind::Latex => latex(text),
        TextKind::Markdown | TextKind::Quarto => front_matter(text),
        TextKind::Typst => typst(text),
    };
    let mut files = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for path in names.into_iter().filter_map(|name| {
        let name = name.trim();
        if name.is_empty() || name.contains("://") {
            return None;
        }
        let mut path = folder.join(name);
        if path.extension().is_none() {
            path.set_extension("bib");
        }
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
            .then_some(path)
    }) {
        if seen.insert(path.clone()) {
            files.push(path);
        }
    }
    files
}

/// Names in `\addbibresource[…]{…}` and `\bibliography{a,b}`, outside comments.
fn latex(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let active = ibis_core::syntax::manuscript::active_latex(text).unwrap_or_default();
    for command in ["\\addbibresource", "\\bibliography"] {
        // A name or a list of them can be written over several lines.
        for rest in active.split(command).skip(1) {
            // `\bibliographystyle` is another command.
            let rest = rest.trim_start();
            let rest = if let Some(options) = rest.strip_prefix('[') {
                options.split_once(']').map_or("", |(_, rest)| rest.trim_start())
            } else {
                rest
            };
            if let Some(argument) = rest.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
                names.extend(argument.0.split(',').map(str::to_owned));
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

/// The file or file list in the first argument of `bibliography(…)`, outside comments.
fn typst(text: &str) -> Vec<String> {
    let code = ibis_core::syntax::manuscript::active_typst(text).unwrap_or_default();
    code.split("bibliography(")
        .skip(1)
        .flat_map(|rest| {
            let mut rest = rest.trim_start();
            let list = rest.starts_with('(');
            if list {
                rest = &rest[1..];
            }
            let mut names = Vec::new();
            while let Some((name, after)) = rest.trim_start().strip_prefix('"').and_then(|s| s.split_once('"')) {
                names.push(name.to_owned());
                if !list {
                    break;
                }
                let Some(next) = after.trim_start().strip_prefix(',') else {
                    break;
                };
                rest = next;
            }
            names
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_named_bibliographies_are_read() {
        let folder = tempfile::tempdir().unwrap();
        let names = [
            "one.bib",
            "二 本.bib",
            "<i>lamp</i>.bib",
            r#"<span class="nocase">X</span>.bib"#,
        ];
        for name in &names[..2] {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        for (kind, text) in [
            ("tex", r"\bibliography{one,二 本}"),
            ("md", "---\nbibliography: [one.bib, '二 本.bib']\n---"),
            ("typ", r#"#bibliography(("one.bib","二 本.bib"), style: "apa")"#),
            ("typ", "#bibliography((\n \"one.bib\", // first\n \"二 本.bib\",\n))"),
        ] {
            let draft = folder.path().join(format!("draft.{kind}"));
            std::fs::write(&draft, text).unwrap();
            let files = own_bibliography(&draft);
            assert_eq!(files, [folder.path().join(names[0]), folder.path().join(names[1])]);
        }
        assert_eq!(latex(&format!("\\bibliography{{{}}}", names.join(","))), names);
    }

    #[test]
    fn each_manuscript_kind_names_its_bibliography() {
        assert_eq!(
            latex(
                r"\begin{verbatim}\end{document}\bibliography{bad}\end{verbatim}
% \end{document}
\bibliography{real}\end {document}\bibliography{late}"
            ),
            ["real"]
        );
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
        assert_eq!(
            typst(
                "/* #bibliography(\"old.bib\")\n/* nested */ #bibliography(\"older.bib\") */\n`#bibliography(\"raw.bib\")`\n#bibliography(\"refs.bib\") // #bibliography(\"late.bib\")\n#show: paper.with(bibliography: bibliography(\"a//b.bib\"))"
            ),
            ["refs.bib", "a//b.bib"]
        );
    }

    #[test]
    fn a_byte_order_mark_or_a_line_break_hides_no_bibliography() {
        let folder = tempfile::tempdir().unwrap();
        for (kind, text) in [
            ("md", "\u{feff}---\nbibliography: refs.bib\n---\n"),
            ("tex", "\u{feff}\\bibliography{refs}"),
            ("tex", "\\bibliography{%\n  refs\n}"),
            ("tex", "\\addbibresource[location=local]\n  {refs.bib}"),
        ] {
            let draft = folder.path().join(format!("draft.{kind}"));
            std::fs::write(&draft, text).unwrap();
            assert_eq!(own_bibliography(&draft), [folder.path().join("refs.bib")], "{text}");
        }
    }

    #[test]
    fn a_missing_bib_beside_the_manuscript_is_named_too() {
        let folder = tempfile::tempdir().unwrap();
        let draft = folder.path().join("draft.tex");
        std::fs::write(&draft, "\\bibliography{gone,refs}\n").unwrap();
        std::fs::write(folder.path().join("refs.bib"), "").unwrap();
        assert_eq!(
            own_bibliography(&draft),
            ["gone.bib", "refs.bib"].map(|name| folder.path().join(name))
        );
    }
}
