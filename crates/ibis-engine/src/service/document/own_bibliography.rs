//! The bibliography a manuscript names as its own: `\addbibresource{refs.bib}` or
//! `\bibliography{refs}` in LaTeX, `bibliography:` in Markdown front
//! matter, `#bibliography("refs.bib")` in Typst. Paths are relative to the manuscript.
//! The app also needs the names of files it could not open.

use crate::Cancellation;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, MAX_TEXT_BYTES, TextKind};
use ibis_core::syntax::manuscript::{bibliography_label, typst_bibliography};
use std::path::{Component, Path, PathBuf};

/// A literal path, or the first line of a declaration we could not read.
pub type BibliographyName = Result<PathBuf, String>;

/// For a picker offer, inspect only one explicitly named sibling. Unlike a
/// document check, never probe other names or open the bibliography here.
pub(crate) fn sibling_bibliography(
    document: &crate::chosen::Chosen,
    cancel: &Cancellation,
) -> Option<(PathBuf, Fingerprint)> {
    let kind = TextKind::of(document)?;
    let folder = document.parent()?;
    if !folder.is_absolute() {
        return None;
    }
    let bytes = ibis_sources::document::read(document, MAX_TEXT_BYTES as u64, super::stop(cancel)).ok()?;
    cancel.check().ok()?;
    let text = ibis_sources::document::without_bom(std::str::from_utf8(&bytes).ok()?);
    let names = named(kind, text, folder);
    let [Ok(file)] = names.as_slice() else { return None };
    let name = file.file_name()?.to_str()?;
    if file.parent() != Some(folder)
        || !file.extension()?.eq_ignore_ascii_case("bib")
        || name.contains([':', '\\'])
        || name.contains(ibis_core::model::is_hidden)
    {
        return None;
    }
    // The caller must match the approved name before even probing it.
    (!cancel.is_cancelled()).then(|| (file.clone(), Fingerprint::of_bytes(&bytes)))
}

/// Keep malformed names out of the paths the window and CLI try to open.
pub fn bibliography_files(
    document: &Path,
    cancel: &Cancellation,
) -> Result<(Vec<PathBuf>, Vec<BibliographyName>), EngineError> {
    let mut files = Vec::new();
    let mut failed = Vec::new();
    for name in read_names(document, cancel)? {
        match name {
            Ok(path)
                if ibis_sources::is_file(&path, &|| cancel.is_cancelled())
                    .map_err(super::super::sources::source_error)? =>
            {
                files.push(path)
            }
            other => failed.push(other),
        }
    }
    Ok((files, failed))
}

pub(crate) struct Bibliography {
    pub engine: Option<crate::Engine>,
    pub first: Option<PathBuf>,
    pub failed: Vec<BibliographyName>,
}

impl crate::Engine {
    /// Includes can name more inputs even though their citations were not checked.
    pub(crate) fn document_inputs(
        &self,
        document: &Path,
        cancel: &Cancellation,
    ) -> Result<(Vec<PathBuf>, bool), EngineError> {
        let Some(kind) = TextKind::of(document) else {
            return Ok(Default::default());
        };
        let root = document.parent().unwrap_or(Path::new(""));
        let mut files = Vec::new();
        let mut unread = false;
        let mut pending = vec![document.to_owned()];
        let mut seen = std::collections::BTreeSet::new();
        let mut left = MAX_TEXT_BYTES;
        let stop = super::stop(cancel);
        while let Some(path) = pending.pop() {
            cancel.check()?;
            if !seen.insert(path.clone()) {
                continue;
            }
            if seen.len() > 64 {
                unread = true;
                break;
            }
            let text = ibis_sources::document::read_text(&path, left as u64, stop.clone());
            cancel.check()?;
            let Ok(text) = text else {
                if path == document {
                    return Err(EngineError::because(
                        ErrorCode::BadInput,
                        ErrorReason::DocumentCitations,
                    ));
                }
                unread = true;
                continue;
            };
            left -= text.len();
            let folder = if kind == TextKind::Typst {
                path.parent().unwrap_or(root)
            } else {
                root
            };
            for name in named_from(kind, &text, folder, root) {
                let Ok(file) = name else {
                    unread = true;
                    continue;
                };
                // The typesetter may find it through a different search path.
                unread |= !ibis_sources::is_file(&file, &|| cancel.is_cancelled()).unwrap_or(false);
                files.push(file);
            }
            let scan = self
                .documents
                .as_ref()
                .and_then(|reader| reader.scan_text(kind, &text, &*stop).ok());
            cancel.check()?;
            let Some(scan) = scan else {
                unread = true;
                continue;
            };
            unread |= !scan.complete() || scan.unresolved_includes;
            for name in scan.unread_files {
                let mut include = if kind == TextKind::Typst && name.starts_with('/') {
                    root.join(name.trim_start_matches('/'))
                } else {
                    folder.join(name)
                };
                if kind == TextKind::Latex && include.extension().is_none() {
                    include.set_extension("tex");
                }
                files.push(include.clone());
                pending.push(include);
            }
        }
        Ok((files, unread))
    }

    /// Exporting or sharing still needs the whole bibliography.
    pub(crate) fn own_bibliography_engine(
        &self,
        document: &Path,
        cancel: &Cancellation,
    ) -> Result<Bibliography, EngineError> {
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
        cancel: &Cancellation,
    ) -> Result<Bibliography, EngineError> {
        let (files, mut failed) = bibliography_files(document, cancel)?;
        if files.is_empty() && failed.is_empty() {
            return Ok(Bibliography {
                engine: None,
                first: None,
                failed,
            });
        }
        for file in &files {
            self.check_granted_file(file)?;
        }
        let engine = self.isolated()?;
        let first = files
            .first()
            .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")))
            .cloned();
        for file in files {
            cancel.check()?;
            if engine.open_file(&file, cancel).is_err() {
                cancel.check()?;
                failed.push(Ok(file));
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

fn read_names(document: &Path, cancel: &Cancellation) -> Result<Vec<BibliographyName>, EngineError> {
    let Some(kind) = TextKind::of(document) else {
        return Ok(Vec::new());
    };
    let text = ibis_sources::document::read_text(document, MAX_TEXT_BYTES as u64, super::stop(cancel));
    cancel.check()?;
    let text = text.map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::DocumentCitations))?;
    Ok(named(kind, &text, document.parent().unwrap_or(Path::new(""))))
}

/// Resolve the names as written. Never probe a path supplied by an AI app.
pub(super) fn named(kind: TextKind, text: &str, folder: &Path) -> Vec<BibliographyName> {
    named_from(kind, text, folder, folder)
}

pub(crate) fn named_from(kind: TextKind, text: &str, folder: &Path, root: &Path) -> Vec<BibliographyName> {
    let names = match kind {
        TextKind::Latex => ibis_core::syntax::manuscript::latex(text).bibliography,
        TextKind::Markdown | TextKind::Quarto => front_matter(text),
        TextKind::Typst => typst_bibliography(text),
    };
    let mut seen = std::collections::BTreeSet::new();
    names
        .into_iter()
        .map(|name| {
            let name = name?;
            if name.is_empty() || name.contains(char::is_control) {
                return Err(bibliography_label(&name));
            }
            if kind == TextKind::Typst {
                // A chapter may use --root .., but a leading slash starts at Typst's root.
                let rooted = name.starts_with('/');
                let mut relative = PathBuf::new();
                for part in Path::new(name.trim_start_matches('/')).components() {
                    match part {
                        Component::Normal(_) => relative.push(part),
                        Component::CurDir => {}
                        Component::ParentDir if !rooted => relative.push(part),
                        Component::ParentDir if relative.pop() => {}
                        _ => return Err(bibliography_label(&name)),
                    }
                }
                return Ok(if rooted { root } else { folder }.join(relative));
            }
            Ok(folder.join(name))
        })
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

/// Read just the bibliography so unrelated front matter cannot hide it.
fn front_matter(text: &str) -> Vec<Result<String, String>> {
    let mut lines = text.split_inclusive('\n');
    if lines.next().map(str::trim_end) != Some("---") {
        return Vec::new();
    }
    let Some(end) = lines.clone().position(|line| matches!(line.trim_end(), "---" | "...")) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    let mut lines = lines.take(end).peekable();
    while let Some(line) = lines.next() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if !matches!(key.trim_end(), "bibliography" | "'bibliography'" | "\"bibliography\"") {
            continue;
        }
        if !names.is_empty() {
            return vec![Err(bibliography_label(line))];
        }
        let mut value = value.to_owned();
        while let Some(next) = lines.next_if(|line| line.starts_with([' ', '\t', '#', '\n', '\r', ']', '-'])) {
            value.push_str(next);
        }
        match yaml_names(&value) {
            Some(files) if !files.is_empty() => names.extend(files.into_iter().map(|file| {
                if file.contains("://") || file.contains(char::is_control) {
                    Err(bibliography_label(line))
                } else {
                    Ok(file)
                }
            })),
            _ => names.push(Err(bibliography_label(line))),
        }
    }
    names
}

/// Accept only literal scalars and flat lists, without expanding YAML aliases.
fn yaml_names(value: &str) -> Option<Vec<String>> {
    use yaml_rust2::parser::{Event, Parser};
    if value.len() > 64 * 1024 {
        return None;
    }
    let mut parser = Parser::new_from_str(value);
    let mut files = Vec::new();
    let mut list = false;
    loop {
        match parser.next_token().ok()?.0 {
            Event::StreamStart | Event::DocumentStart => {}
            Event::SequenceStart(0, None) if !list => list = true,
            Event::Scalar(name, _, 0, None) if !name.is_empty() => {
                files.push(name.trim_end_matches(['\r', '\n']).to_owned())
            }
            Event::SequenceEnd => list = false,
            Event::DocumentEnd => return Some(files),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own_bibliography(document: &Path) -> Vec<PathBuf> {
        read_names(document, &Cancellation::default())
            .unwrap()
            .into_iter()
            .flatten()
            .collect()
    }

    fn typst(text: &str) -> Vec<String> {
        typst_bibliography(text).into_iter().map(Result::unwrap).collect()
    }

    fn latex(text: &str) -> Vec<String> {
        ibis_core::syntax::manuscript::latex(text)
            .bibliography
            .into_iter()
            .map(Result::unwrap)
            .collect()
    }

    fn front_matter(text: &str) -> Vec<String> {
        super::front_matter(text).into_iter().map(Result::unwrap).collect()
    }

    #[test]
    fn manuscript_guard_reads_every_yaml_list_item() {
        for item in ["-\n  b.bib", "-\tb.bib"] {
            let text = format!("---\ntitle: [\nbibliography:\n- a.bib\n{item}\n---");
            assert_eq!(front_matter(&text), ["a.bib", "b.bib"]);
        }
    }

    #[test]
    fn manuscript_guard_reads_quoted_bibliography_keys() {
        for key in ["'bibliography'", "\"bibliography\"", "bibliography "] {
            assert_eq!(front_matter(&format!("---\n{key}: refs.bib\n---")), ["refs.bib"]);
        }
    }

    #[test]
    fn manuscript_guard_rejects_duplicate_bibliographies() {
        let names = super::front_matter("---\nbibliography: a.bib\nbibliography: b.bib\n---");
        assert!(matches!(names.as_slice(), [Err(_)]));
    }

    #[test]
    fn manuscript_check_reads_the_same_front_matter_as_the_document() {
        let folder = tempfile::tempdir().unwrap();
        let draft = ibis_sources::real_path(folder.path()).unwrap().join("draft.md");
        for value in [
            "refs.bib # sources",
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
            (
                "draft.md",
                "---\nbibliography: 'broken.bib\n---",
                "bibliography: 'broken.bib",
            ),
            ("draft.tex", "\\bibliography{broken.bib", r"\bibliography{broken.bib"),
        ] {
            let draft = ibis_sources::real_path(folder.path()).unwrap().join(name);
            std::fs::write(&draft, text).unwrap();
            std::fs::write(draft.with_file_name("broken.bib"), "@book{x,title={Wrong}}").unwrap();
            let opened = engine
                .bibliography_for_check(&draft, &crate::Cancellation::default())
                .unwrap();
            assert_eq!(opened.failed, [Err(raw.to_owned())]);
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
            [
                Err(r"\addbibresource".to_owned()),
                Ok(PathBuf::from("lantern.bib")),
                Ok(PathBuf::from("two.bib")),
                Ok(PathBuf::from("three.bib")),
                Err(r"\bibliography".to_owned()),
            ]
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
        let folder = ibis_sources::real_path(folder.path()).unwrap();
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
            ["real.bib"]
        );
        assert_eq!(
            latex("\\bibliographystyle{plain}\n% \\bibliography{old}\n\\bibliography{refs, more}\n"),
            ["refs.bib", "more.bib"]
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
        let folder = ibis_sources::real_path(folder.path()).unwrap();
        for (kind, text) in [
            ("md", "\u{feff}---\nbibliography: refs.bib\n---\n"),
            ("tex", "\u{feff}\\bibliography{refs}"),
            ("tex", "\\bibliography{%\n  refs\n}"),
            ("tex", "\\addbibresource[location=local]\n  {refs.bib}"),
        ] {
            let draft = folder.join(format!("draft.{kind}"));
            std::fs::write(&draft, text).unwrap();
            assert_eq!(own_bibliography(&draft), [folder.join("refs.bib")], "{text}");
        }
    }

    #[test]
    fn a_missing_bib_beside_the_manuscript_is_named_too() {
        let folder = tempfile::tempdir().unwrap();
        let folder = ibis_sources::real_path(folder.path()).unwrap();
        let draft = folder.join("draft.tex");
        std::fs::write(&draft, "\\bibliography{gone,refs}\n").unwrap();
        std::fs::write(folder.join("refs.bib"), "").unwrap();
        assert_eq!(
            own_bibliography(&draft),
            ["gone.bib", "refs.bib"].map(|name| folder.join(name))
        );
    }

    #[test]
    fn reread_indented_scalar_names_the_library() {
        assert_eq!(
            front_matter("---\nbibliography:\n  refs.bib\ntitle: Sun\n---"),
            ["refs.bib"]
        );
    }

    #[test]
    fn reread_only_legacy_bibliography_supplies_the_extension() {
        for (kind, text, expected) in [
            (TextKind::Markdown, "---\nbibliography: refs # local\n---", "refs"),
            (TextKind::Quarto, "---\nbibliography: refs\n---", "refs"),
            (TextKind::Latex, r"\addbibresource{refs}", "refs"),
            (TextKind::Latex, r"\bibliography{refs}", "refs.bib"),
        ] {
            assert_eq!(named(kind, text, Path::new("")), [Ok(PathBuf::from(expected))]);
        }
    }

    #[test]
    fn reread_typst_chapter_can_name_a_parent_library() {
        let folder = Path::new("project/chapters");
        let text = r#"#bibliography("../refs.bib")"#;
        assert_eq!(named(TextKind::Typst, text, folder), [Ok(folder.join("../refs.bib"))]);
    }

    #[test]
    fn reread_typst_stays_under_the_project_root() {
        let folder = Path::new("project");
        assert_eq!(
            named(TextKind::Typst, r#"#bibliography(title: none, "/refs.bib")"#, folder),
            [Ok(folder.join("refs.bib"))]
        );
        assert_eq!(
            named(TextKind::Typst, r#"#bibliography("/part/../refs.bib")"#, folder),
            [Ok(folder.join("refs.bib"))]
        );
    }

    #[test]
    fn reread_typst_rooted_names_cannot_climb_out() {
        for name in ["/../refs.bib", "/part/../../refs.bib"] {
            let text = format!(r#"#bibliography("{name}")"#);
            let names = named(TextKind::Typst, &text, Path::new("project/chapters"));
            assert!(matches!(names.as_slice(), [Err(_)]), "{name}");
        }
    }

    #[test]
    fn reread_unsupported_declarations_never_select_the_open_library() {
        let folder = tempfile::tempdir().unwrap();
        let root = ibis_sources::real_path(folder.path()).unwrap();
        let engine = crate::Engine::new().unwrap();
        for (ext, text) in [
            ("typ", r#"#bibliography(bytes(read("refs.bib")))"#),
            ("typ", "#bibliography(sources)"),
            ("tex", r"\addbibresource[location=remote]{remote.bib}"),
            ("md", "---\nbibliography: https://example.org/r.bib\n---"),
            ("md", "---\nbibliography: *sources\n---"),
        ] {
            let draft = root.join(format!("paper.{ext}"));
            std::fs::write(&draft, text).unwrap();
            let found = engine
                .bibliography_for_check(&draft, &crate::Cancellation::default())
                .unwrap();
            assert_eq!(found.failed.len(), 1, "{text}");
            assert!(found.engine.unwrap().libraries().unwrap().libraries.is_empty());
        }
    }

    #[test]
    fn reread_yaml_flows_and_block_scalars() {
        assert_eq!(
            front_matter("---\nbibliography: [a.bib,\n b.bib]\n---"),
            ["a.bib", "b.bib"]
        );
        for (indicator, body) in [(">-", "my\n  refs.bib"), ("|-", "my refs.bib")] {
            assert_eq!(
                front_matter(&format!("---\nbibliography: {indicator}\n  {body}\n...")),
                ["my refs.bib"]
            );
        }
    }

    #[test]
    fn reread_unclosed_front_matter_is_prose() {
        assert!(front_matter("---\nbibliography: old.bib # example\n\n[@x]").is_empty());
    }

    #[test]
    fn reread_a_broken_name_never_prints_the_chapter() {
        let text = format!("\\addbibresource[datatype={}\nChapter", "雪".repeat(1000));
        let found = named(TextKind::Latex, &text, Path::new(""));
        let name = found[0].as_ref().unwrap_err();
        assert!(name.chars().count() <= 80 && !name.contains("Chapter"));
    }
}
