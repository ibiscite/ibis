//! The `.bib` a manuscript names as its own: `\addbibresource{refs.bib}` or
//! `\bibliography{refs}` in LaTeX, `bibliography:` in Markdown front
//! matter, `#bibliography("refs.bib")` in Typst. Paths are relative to the manuscript.
//! The app also needs the names of files it could not open.

use ibis_core::contract::{MAX_TEXT_BYTES, TextKind};
use ibis_core::syntax::manuscript::{latex_bibliography, typst_bibliography as typst};
use std::path::{Path, PathBuf};

/// Paths a local manuscript names, including files that do not exist.
pub fn own_bibliography(document: &Path) -> Vec<PathBuf> {
    read_names(document).into_iter().flatten().collect()
}

/// Keep malformed names out of the paths the window and CLI try to open.
pub fn bibliography_files(document: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut failed = Vec::new();
    for name in read_names(document) {
        match name {
            Ok(path) if path.is_file() => files.push(path),
            Ok(path) | Err(path) => failed.push(path),
        }
    }
    (files, failed)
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
        let (files, mut failed) = bibliography_files(document);
        if files.is_empty() && failed.is_empty() {
            return Ok(Bibliography {
                engine: None,
                first: None,
                failed,
            });
        }
        let engine = self.isolated()?;
        let first = files.first().cloned();
        for file in files {
            cancel.check()?;
            if engine.open_file(&file, cancel).is_err() {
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

pub(super) type Name = Result<PathBuf, PathBuf>;

fn read_names(document: &Path) -> Vec<Name> {
    let Some(kind) = TextKind::of(document) else {
        return Vec::new();
    };
    let Ok(text) = ibis_sources::document::read_text(document, MAX_TEXT_BYTES as u64, std::sync::Arc::new(|| false))
    else {
        return Vec::new();
    };
    named(kind, &text, document.parent().unwrap_or(Path::new("")))
}

/// Resolve the names as written. Never probe a path supplied by an AI app.
pub(super) fn named(kind: TextKind, text: &str, folder: &Path) -> Vec<Name> {
    let names = match kind {
        TextKind::Latex => latex_bibliography(text),
        TextKind::Markdown | TextKind::Quarto => front_matter(text),
        TextKind::Typst => typst(text).into_iter().map(Ok).collect(),
    };
    let mut seen = std::collections::BTreeSet::new();
    names
        .into_iter()
        .filter_map(|name| {
            let name = match name {
                Ok(name) => name,
                Err(raw) => return Some(Err(folder.join(raw))),
            };
            if name.is_empty() || name.contains("://") {
                return None;
            }
            let mut path = folder.join(name);
            if path.extension().is_none() {
                path.set_extension("bib");
            }
            Some(if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
                Ok(path)
            } else {
                Err(path)
            })
        })
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// Read just the bibliography so unrelated front matter cannot hide it.
fn front_matter(text: &str) -> Vec<Result<String, String>> {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut listing = false;
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            break;
        }
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let value = if let Some(value) = line.strip_prefix("bibliography:") {
            let value = value.trim();
            listing = value.is_empty() || value.starts_with('#');
            if listing {
                continue;
            }
            value
        } else if listing && let Some(item) = trimmed.strip_prefix('-').filter(|s| s.starts_with(char::is_whitespace)) {
            item.trim()
        } else {
            listing = false;
            continue;
        };
        match yaml_names(value) {
            Some(files) => names.extend(files.into_iter().map(Ok)),
            None => names.push(Err(value.to_owned())),
        }
    }
    names
}

/// Accept only literal scalars and flat lists, without expanding YAML aliases.
fn yaml_names(value: &str) -> Option<Vec<String>> {
    use yaml_rust2::parser::{Event, Parser};
    let mut parser = Parser::new_from_str(value);
    let mut files = Vec::new();
    let mut list = false;
    loop {
        match parser.next_token().ok()?.0 {
            Event::StreamStart | Event::DocumentStart => {}
            Event::SequenceStart(0, None) if !list => list = true,
            Event::Scalar(name, _, 0, None) if !name.is_empty() => files.push(name),
            Event::SequenceEnd => list = false,
            Event::DocumentEnd => return Some(files),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn latex(text: &str) -> Vec<String> {
        latex_bibliography(text).into_iter().map(Result::unwrap).collect()
    }

    fn front_matter(text: &str) -> Vec<String> {
        super::front_matter(text).into_iter().map(Result::unwrap).collect()
    }

    #[test]
    fn manuscript_check_reads_the_same_front_matter_as_the_document() {
        let folder = tempfile::tempdir().unwrap();
        let draft = folder.path().canonicalize().unwrap().join("draft.md");
        for value in [
            "refs.bib # sources",
            "refs # sources",
            "[refs.bib] # sources",
            "# sources\n- \"refs.bib\"  # x",
        ] {
            std::fs::write(&draft, format!("\u{feff}---\r\nbibliography: {value}\r\n---\r\n")).unwrap();
            assert_eq!(own_bibliography(&draft), [draft.with_file_name("refs.bib")]);
        }
    }

    #[test]
    fn manuscript_check_reads_quoted_names_and_list_comments() {
        assert_eq!(front_matter("---\nbibliography: a#b.bib # x\n---"), ["a#b.bib"]);
        for value in [
            r#"['a,#]''s.bib', "b\".bib"] # sources"#,
            " # sources\n  - 'a,#]''s.bib'\n\n  # more\n  - \"b\\\".bib\"  # x",
            "\n- 'a,#]''s.bib'\n# more\n- \"b\\\".bib\"",
        ] {
            assert_eq!(
                front_matter(&format!("---\nbibliography: {value}\n---")),
                ["a,#]'s.bib", "b\".bib"]
            );
        }
    }

    #[test]
    fn manuscript_check_keeps_unreadable_names() {
        let folder = tempfile::tempdir().unwrap();
        let engine = crate::Engine::new().unwrap();
        for (name, text, raw) in [
            ("draft.md", "---\nbibliography: 'broken.bib\n---", "'broken.bib"),
            ("draft.tex", "\\bibliography{broken.bib", "broken.bib"),
        ] {
            let draft = folder.path().canonicalize().unwrap().join(name);
            std::fs::write(&draft, text).unwrap();
            std::fs::write(draft.with_file_name("broken.bib"), "@book{x,title={Wrong}}").unwrap();
            let opened = engine
                .bibliography_for_check(&draft, &crate::Cancellation::default())
                .unwrap();
            assert_eq!(opened.failed, [draft.with_file_name(raw)]);
            assert!(opened.engine.unwrap().libraries().unwrap().libraries.is_empty());
        }
    }

    #[test]
    fn manuscript_check_reads_active_latex_across_lines() {
        let text = r"\bibliographystyle{plain} \bibliographyunit{bad}
\addbibresource
  [location=remote]{bad.bib}
\addbibresource
  [datatype=bibtex]
  {lan% join
    tern.bib}
\bibliography
 {two,
   three, https://example.org/no.bib}";
        assert_eq!(
            named(TextKind::Latex, text, Path::new("")),
            ["lantern.bib", "two.bib", "three.bib"].map(|name| Ok(PathBuf::from(name)))
        );
    }

    #[test]
    fn manuscript_check_skips_typst_named_arguments() {
        assert_eq!(
            typst(
                r#"#bibliography(title: none, "refs.bib")
bibliography(style: "apa", title: text("skip,).bib"), ("a.bib", "b.bib"))"#
            ),
            ["refs.bib", "a.bib", "b.bib"]
        );
    }

    #[test]
    fn all_named_bibliographies_are_read() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().canonicalize().unwrap();
        let names = [
            "one.bib",
            "二 本.bib",
            "<i>lamp</i>.bib",
            r#"<span class="nocase">X</span>.bib"#,
        ];
        for name in &names[..2] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        for (kind, text) in [
            ("tex", r"\bibliography{one,二 本}"),
            ("md", "---\nbibliography: [one.bib, '二 本.bib']\n---"),
            ("typ", r#"#bibliography(("one.bib","二 本.bib"), style: "apa")"#),
            ("typ", "#bibliography((\n \"one.bib\", // first\n \"二 本.bib\",\n))"),
        ] {
            let draft = folder.join(format!("draft.{kind}"));
            std::fs::write(&draft, text).unwrap();
            let files = own_bibliography(&draft);
            assert_eq!(files, [folder.join(names[0]), folder.join(names[1])]);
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
            ["refs", "more"]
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
        let folder = folder.path().canonicalize().unwrap();
        let draft = folder.join("draft.tex");
        std::fs::write(&draft, "\\bibliography{gone,refs}\n").unwrap();
        std::fs::write(folder.join("refs.bib"), "").unwrap();
        assert_eq!(
            own_bibliography(&draft),
            ["gone.bib", "refs.bib"].map(|name| folder.join(name))
        );
    }
}
