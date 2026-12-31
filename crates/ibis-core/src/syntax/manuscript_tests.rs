use super::*;
use std::path::Path;

fn keys(kind: TextKind, text: &str) -> Vec<(usize, usize, Vec<String>)> {
    let read = scan(kind, text, &|| false);
    assert!(read.problems.is_empty(), "{:?}", read.problems);
    cited(read)
}

fn cited(read: Manuscript) -> Vec<(usize, usize, Vec<String>)> {
    read.citations
        .into_iter()
        .map(|cited| {
            (
                cited.place.line,
                cited.place.column,
                cited.cites.into_iter().map(|cite| cite.key).collect(),
            )
        })
        .collect()
}

fn of(entries: &[(usize, usize, &[&str])]) -> Vec<(usize, usize, Vec<String>)> {
    entries
        .iter()
        .map(|(line, column, keys)| (*line, *column, keys.iter().map(|key| (*key).to_owned()).collect()))
        .collect()
}

#[test]
fn source_comments_skip_strings_tags_and_code_and_keep_character_positions() {
    use comments::Source::*;
    let python = r####"@decorator
def model(): pass
value = """not prose
# [@docstring]
"""
log = f"{table["# [@inner]"]} {n:#x} # [@outer]"
text = r'# [@string]'
é = 3  # method [@vale2024, p. 4; -@fen2023]
# @param x `[@example]`
"####;
    let rust = r####"fn model<'a>(x: &'a str) {
    let quote = '"';
    let s = "escaped \" // [@fake]";
    let r = br##"not "# /* [@raw] */"##;
    /* nested /* note */ [@vale2024, p. 4; -@fen2023] */ let n = 1;
    // @param x `[@example]`
}"####;
    for (source, text, line, column) in [(Python, python, 8, 17), (Rust, rust, 5, 26)] {
        let read = comments::scan(source, text, &|| false);
        assert!(read.problems.is_empty(), "{:?}", read.problems);
        let [citation] = read.citations.as_slice() else {
            panic!("{:?}", read.citations)
        };
        assert_eq!((citation.place.line, citation.place.column), (line, column));
        assert_eq!(citation.cites[0].key, "vale2024");
        assert_eq!(citation.cites[0].locator.as_ref().unwrap().value, "4");
        assert_eq!(citation.cites[1].key, "fen2023");
        assert!(citation.cites[1].suppress_author);
        assert_eq!(
            citation.end.unwrap().column,
            column + "[@vale2024, p. 4; -@fen2023]".len()
        );
        assert!(!comments::scan(source, text, &|| true).complete());
    }
}

#[test]
fn source_comments_after_formatted_strings_operators_and_escapes() {
    use comments::Source::*;
    for (source, code) in [
        (Python, r##"pattern = rf"{n}\s*\{{""##),
        (Python, r##"value = f"{s[1:].lstrip('{')}""##),
        (Python, r##"if"{" in s: pass"##),
        (Python, "# out = [W @ x + b]"),
        (Rust, r##"let pair = ('\u{41}','"');"##),
        (Rust, r##"let pair = ('\x41','"');"##),
        (Rust, "// [first @ .., last]"),
    ] {
        let mark = if source == Python { "#" } else { "//" };
        let text = format!("{code}\n{mark} [@ghost]");
        let read = comments::scan(source, &text, &|| false);
        assert!(read.problems.is_empty(), "{code}: {:?}", read.problems);
        assert_eq!(read.citations.len(), 1, "{code}");
        assert_eq!(read.citations[0].cites[0].key, "ghost");
        assert_eq!(read.citations[0].place.line, 2);
    }
    for (source, text) in [(Python, "x = \"\"\"\n# [@ghost]"), (Rust, "r#\"\n// [@ghost]")] {
        assert!(!comments::scan(source, text, &|| false).complete());
    }
}

#[test]
fn source_comments_do_not_change_markdown_or_enable_manuscript_edits() {
    for name in ["example.py", "example.rs"] {
        assert!(TextKind::of(Path::new(name)).is_none());
    }
    let text = "```python\n# [@example]\n```\n\n    // [@sample]\n\nSee [@vale2024].";
    assert_eq!(keys(TextKind::Markdown, text), of(&[(7, 5, &["vale2024"])]));
}

#[test]
fn quarto_citations_are_read_outside_code_and_comments() {
    let text = "---\nauthor: \"Mail @nobody\"\nbibliography: refs.bib\n---\n\
Lanterns guide ships [@vale2024, p. 12; -@fen2023].\n\
Écrit par @okafor2031 [ch. 2], see @fig-map and [@sec-intro].\n\n\
```python\nprint(\"@inside\")\n```\n\
Inline `@code` and <!-- @hidden\nstill --> text, mail me@example.org.\n";
    assert_eq!(
        keys(TextKind::Quarto, text),
        of(&[(5, 22, &["vale2024", "fen2023"]), (6, 11, &["okafor2031"])])
    );
    let read = scan(TextKind::Quarto, text, &|| false);
    assert!(read.complete());
    assert_eq!(read.citations[1].cites[0].locator.as_ref().unwrap().value, "2");
    assert!(read.citations[1].narrative);
}

#[test]
fn a_reference_the_text_holds_itself_is_known_and_skipped_text_cites_nothing() {
    let read = |kind, text: &str| {
        let read = scan(kind, text, &|| false);
        let cited = read.citations.iter().flat_map(|c| &c.cites).map(|c| c.key.clone());
        (cited.collect::<Vec<_>>(), read.own_keys)
    };
    let front = "---\nreferences:\n- type: book\n  id: own2020\n- id: 'two'\nbibliography: a.bib\n---\n\n[@own2020]\n";
    let (cited, own) = read(TextKind::Markdown, front);
    assert_eq!(
        (cited, own),
        (vec!["own2020".into()], vec!["own2020".into(), "two".into()])
    );
    let (cited, own) = read(
        TextKind::Latex,
        "\\iffalse \\cite{a} \\ifx x\\cite{b}\\fi \\cite{c} % \\fi\n\\else \\cite{d}\\fi \\cite{e}\n\
         \\iffalse\\cite{f}\\fi\\cite{g}\\bibitem[E 2000]{e} \\bibitem{g} \\iffalse \\cite{h}",
    );
    assert_eq!(cited, ["d", "e", "g", "h"]);
    assert_eq!(own, ["e", "g"]);
}

#[test]
fn front_matter_that_is_printed_is_read_and_nocite_may_name_everything() {
    let text = "---\ntitle: \"After @fen2023\"\nauthor: \"@handle\"\nabstract: |\n  Lanterns [@reed2021].\n\n  Ships.\n\
nocite: '@berg2020, @nokey9'\nbibliography: refs.bib\n---\nAs @vale2020 shows.\n";
    assert_eq!(
        keys(TextKind::Quarto, text),
        of(&[
            (2, 15, &["fen2023"]),
            (5, 12, &["reed2021"]),
            (8, 10, &["berg2020"]),
            (8, 21, &["nokey9"]),
            (11, 4, &["vale2020"]),
        ])
    );
    for list in [
        "[\"@vale2020\", \"@fen2023\"]",
        "\n  - \"@vale2020\"\n  - \"@fen2023\"",
        "|\n  @vale2020,\n  @fen2023",
    ] {
        let text = format!("---\nnocite: {list}\n---\nText.\n");
        assert_eq!(keys(TextKind::Markdown, &text).len(), 2, "{text}");
    }
    let everything = |text: &str| scan(TextKind::Markdown, text, &|| false).cites_everything;
    assert!(everything("---\nnocite: \"@*\"\n---\nText.\n"));
    assert!(everything("---\nnocite: |\n  @*\n---\nText.\n"));
    assert!(!everything("---\ntitle: \"@*\"\n---\nText @*.\n"));
}

#[test]
fn a_key_starts_and_ends_at_typographic_marks() {
    for text in [
        "@vale2020’s",
        "@vale2020—shown",
        "@vale2020…",
        "“@vale2020”",
        "—@vale2020",
        "**@vale2020**",
        "@vale2020--shown",
        "~@vale2020 ",
    ] {
        for kind in [TextKind::Markdown, TextKind::Typst] {
            // Typst takes a hyphen into a label.
            if kind == TextKind::Typst && text.contains("--") {
                continue;
            }
            let read = scan(kind, text, &|| false);
            let keys: Vec<_> = read
                .citations
                .iter()
                .flat_map(|cited| &cited.cites)
                .map(|cite| cite.key.as_str())
                .collect();
            assert_eq!(keys, ["vale2020"], "{kind:?} {text}");
        }
    }
    let none = "me@example.org, https://example.org/@reader and https://example.org/?by=@reader";
    assert!(keys(TextKind::Markdown, none).is_empty());
}

#[test]
fn a_damaged_marker_stops_only_its_paragraph() {
    let text = "Opened [@vale2024, p. 12 and never closed.\r\n\r\nLater [@fen2023].\n";
    let read = scan(TextKind::Markdown, text, &|| false);
    assert_eq!(
        read.problems,
        [ScanFinding {
            place: Place {
                aside: false,
                line: 1,
                column: 8
            },
            kind: ScanProblem::Unclosed
        }]
    );
    assert_eq!(read.citations.len(), 1);
    assert_eq!(
        read.citations[0].place,
        Place {
            aside: false,
            line: 3,
            column: 7
        }
    );
    assert!(read.complete());
}

#[test]
fn a_fence_ignores_quote_markers_in_its_code() {
    let text = "~~~md\n> ~~~\n[@a]\n~~~\n\n[@a]\n";
    assert_eq!(keys(TextKind::Markdown, text), of(&[(6, 1, &["a"])]));
}

#[test]
fn a_fence_ends_with_its_quote() {
    let text = "> ~~~\n> [@x]\n\n[@a]\n";
    assert_eq!(keys(TextKind::Markdown, text), of(&[(4, 1, &["a"])]));
}

#[test]
fn an_unclosed_fence_hides_the_rest_and_unclosed_front_matter_hides_nothing() {
    assert!(keys(TextKind::Markdown, "Text.\n~~~~\n[@hidden]\n").is_empty());
    assert_eq!(keys(TextKind::Markdown, "---\n[@shown]\n"), of(&[(2, 1, &["shown"])]));
}

#[test]
fn latex_commands_of_every_package_are_read_and_comments_skipped() {
    let text = "As \\citet{vale2024} shows % \\cite{commented}\n\
and \\parencite[see][p.~4]{fen2023, okafor2031}, also \\autocites(all)[p.~1]{vale2024}[ch.~2]{marsh2030}.\n\
\\begin{verbatim}\n\\cite{verbatim}\n\\end{verbatim}\n\
\\verb|\\cite{inline}| \\volcite{3}[45]{lark2029} \\nocite{*} \\citestyle{apa} \\% \\cite{after}\n";
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[
            (1, 4, &["vale2024"]),
            (2, 5, &["fen2023", "okafor2031"]),
            (2, 54, &["vale2024", "marsh2030"]),
            (6, 22, &["lark2029"]),
            (6, 78, &["after"]),
        ])
    );
    let read = scan(TextKind::Latex, text, &|| false);
    assert!(read.cites_everything);
    assert!(read.citations[0].narrative);
    // A volume citation's pages are its locator.
    assert_eq!(read.citations[3].cites[0].locator.as_ref().unwrap().value, "45");
}

#[test]
fn latex_reads_natbib_aliases_only_in_active_branches() {
    let text = r"\defcitealias{tide}{Paper I}
\iftrue
\citetalias{tide}
\iffalse\cite{draft}\else\citepalias{reef}\fi
\else
\input{old}\nocite{*}\bibliography{draft}\end{document}
\fi
\cite{shore}";
    let read = scan(TextKind::Latex, text, &|| false);
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[(3, 1, &["tide"]), (4, 26, &["reef"]), (8, 1, &["shore"])])
    );
    assert!(read.citations[0].narrative);
    assert!(!read.citations[1].narrative);
    assert!(!read.cites_everything && read.unread_files.is_empty());
    assert!(latex(text).bibliography.is_empty());
}

#[test]
fn latex_unless_inverts_only_literal_tests() {
    let text = r"\unless\iftrue
\cite{hidden}
\else
\cite{reef}
\fi
\unless % the next control sequence is still the test
\iffalse
\cite{tide}
\else
\cite{hidden}
\fi
\unless\ifvoid0
\cite{uncertain}
\else
\cite{also_uncertain}
\fi
\cite{shore}";
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[
            (4, 1, &["reef"]),
            (8, 1, &["tide"]),
            (13, 1, &["uncertain"]),
            (15, 1, &["also_uncertain"]),
            (17, 1, &["shore"]),
        ])
    );
}

#[test]
fn latex_skips_both_branches_of_a_nested_box_test_in_inactive_text() {
    let text = r"\iffalse
\ifvoid0
\cite{empty_box}
\else
\cite{full_box}\input{draft}\end{document}
\fi
\cite{still_hidden}
\else
\cite{reef}
\fi
\cite{shore}";
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[(9, 1, &["reef"]), (11, 1, &["shore"])])
    );
    assert!(scan(TextKind::Latex, text, &|| false).unread_files.is_empty());
}

#[test]
fn latex_aliases_and_possible_document_ends_do_not_hide_later_citations() {
    let text = r"\let\ifanon = \iffalse
\ifanon\cite{first}\else\cite{second}\fi
\let\citealias\cite
\cite{last}";
    let read = scan(TextKind::Latex, text, &|| false);
    assert!(read.complete());
    assert_eq!(
        cited(read),
        of(&[(2, 8, &["first"]), (2, 25, &["second"]), (4, 1, &["last"])])
    );
    let text = r"\ifdefined\NeverDefined\end{document}\fi
\cite{live}
\end{document}
\cite{past}";
    let read = scan(TextKind::Latex, text, &|| false);
    assert!(!read.complete());
    assert_eq!(read.problems[0].kind, ScanProblem::UncertainBranch);
    assert_eq!(cited(read), of(&[(2, 1, &["live"])]));
    assert!(super::keys(TextKind::Latex, text, &|| false).is_none());
}

#[test]
fn latex_conditional_operands_do_not_open_tests_or_citations() {
    let text = r"\ifdefined % this command is the operand
\iffalse
\cite{live}
\fi
\newif\ifanon
\ifx\ifanon\iftrue
\cite{first}
\else
\cite{second}
\fi
\ifdefined\cite{operand}\fi
\cite{shore}";
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[
            (3, 1, &["live"]),
            (7, 1, &["first"]),
            (9, 1, &["second"]),
            (12, 1, &["shore"])
        ])
    );
    assert!(scan(TextKind::Latex, text, &|| false).complete());
}

#[test]
fn latex_skips_raw_conditional_tokens_and_argument_macros_in_inactive_text() {
    let text = r"\iffalse
\ifx\iffalse\fi\fi
\ifthenelse{\boolean{draft}}{\cite{draft}\end{document}}{}
\ifbool{draft}{\cite{draft}}{}
\iftoggle{draft}{\cite{draft}}{}
\else
\cite{reef}
\fi
\cite{shore}";
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[(7, 1, &["reef"]), (9, 1, &["shore"])])
    );
    assert!(scan(TextKind::Latex, text, &|| false).complete());
}

#[test]
fn latex_reports_uncertain_coverage_when_an_inactive_branch_may_contain_an_unknown_test() {
    let text = r"\iffalse
\end{document}
\ifmyflag\cite{unknown}\fi
\else
\cite{live}
\fi";
    let read = scan(TextKind::Latex, text, &|| false);
    assert!(!read.complete());
    assert_eq!(read.problems[0].kind, ScanProblem::UncertainBranch);
    assert_eq!(read.problems[0].place.line, 3);
    assert_eq!(cited(read), of(&[(3, 10, &["unknown"]), (5, 1, &["live"])]));
    assert!(super::keys(TextKind::Latex, text, &|| false).is_none());
}

#[test]
fn latex_keeps_an_else_when_an_undeclared_test_may_own_it() {
    let text = r"\iftrue\ifmyflag
\cite{first}
\else
\cite{second}
\fi\fi
\iffalse\cite{hidden}\fi
\cite{shore}";
    let read = scan(TextKind::Latex, text, &|| false);
    assert!(!read.complete());
    assert_eq!(read.problems[0].kind, ScanProblem::UncertainBranch);
    assert_eq!(
        cited(read),
        of(&[(2, 1, &["first"]), (4, 1, &["second"]), (7, 1, &["shore"])])
    );
}

#[test]
fn latex_tracks_newif_tests_without_opening_a_test_at_the_declaration() {
    let text = r"\newif % a declaration, not a test
\ifnotes
\iftrue\ifnotes
\cite{first}
\else
\cite{second}
\fi\else\cite{hidden}\fi
\iffalse\ifnotes\else\cite{hidden}\fi\cite{hidden}\else
\cite{shore}
\fi";
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[(4, 1, &["first"]), (6, 1, &["second"]), (9, 1, &["shore"])])
    );
}

#[test]
fn latex_does_not_open_a_test_for_an_argument_style_macro() {
    let text = r"\iftrue
\ifbool{draft}{\cite{reef}}{}
\else
\cite{hidden}
\fi
\cite{shore}";
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[(2, 16, &["reef"]), (6, 1, &["shore"])])
    );
}

#[test]
fn latex_stops_at_an_active_end_document() {
    let text = concat!(
        "Before \\cite{vale2024}.\n",
        "% \\end{document}\n",
        "\\begin{verbatim}\n\\end{document}\n\\end{verbatim}\n",
        "\\verb|\\end{document}| \\\\end{document}\n",
        "Still active \\cite{fen2023}.\n",
        "\\end{document}\n",
        "Old notes \\cite{after2025} and \\input{chapters/old}.\n",
    );
    let read = scan(TextKind::Latex, text, &|| false);
    assert_eq!(
        keys(TextKind::Latex, text),
        of(&[(1, 8, &["vale2024"]), (7, 14, &["fen2023"])])
    );
    assert!(read.unread_files.is_empty(), "{:?}", read.unread_files);
}

#[test]
fn an_unclosed_latex_citation_is_a_problem() {
    let read = scan(TextKind::Latex, "Fine \\cite{vale2024}. Broken \\cite{fen2023", &|| {
        false
    });
    assert_eq!(read.citations.len(), 1);
    assert_eq!(read.problems[0].kind, ScanProblem::Unclosed);
    assert_eq!(
        read.problems[0].place,
        Place {
            aside: false,
            line: 1,
            column: 30
        }
    );
}

#[test]
fn typst_references_to_the_documents_own_labels_are_not_citations() {
    let text = "= Intro <intro>\nSee @intro and @vale2024[p. 7], #cite(<fen2023>) and #cite(label(\"okafor-2031\")).\n\
// @commented https://example.org/@path\n/* @a /* @b */ @c */ `@raw` mail me@example.org \\@escaped.\n\
#link(\"https://example.org/@handle\")[x] ends @marsh2030.\n";
    assert_eq!(
        keys(TextKind::Typst, text),
        of(&[
            (2, 16, &["vale2024"]),
            (2, 33, &["fen2023"]),
            (2, 54, &["okafor-2031"]),
            (5, 46, &["marsh2030"]),
        ])
    );
}

#[test]
fn a_pathological_text_is_read_in_part_and_says_so() {
    let text = "[@a ".repeat(200_000);
    let read = scan(TextKind::Markdown, &text, &|| false);
    assert!(!read.complete() || read.problems.iter().any(|p| p.kind == ScanProblem::Unclosed));
    let brackets = "[".repeat(300_000);
    let read = scan(TextKind::Markdown, &brackets, &|| false);
    assert!(read.citations.is_empty());
    let read = scan(TextKind::Latex, &"\\cite[".repeat(100_000), &|| false);
    assert!(read.citations.is_empty());
    let cancelled = scan(TextKind::Typst, &"@a ".repeat(100_000), &|| true);
    assert!(!cancelled.complete());
}

#[test]
fn kinds_follow_the_extension() {
    for (name, kind) in [
        ("a.md", Some(TextKind::Markdown)),
        ("a.QMD", Some(TextKind::Quarto)),
        ("a.Rmd", Some(TextKind::Markdown)),
        ("a.tex", Some(TextKind::Latex)),
        ("a.typ", Some(TextKind::Typst)),
        ("a.docx", None),
        ("a", None),
    ] {
        assert_eq!(TextKind::of(Path::new(name)), kind, "{name}");
    }
}

#[test]
fn comments_and_code_spans_are_read_in_one_pass_within_paragraphs() {
    assert_eq!(
        keys(TextKind::Markdown, "Use `<!--` then [@ghost].\n"),
        of(&[(1, 17, &["ghost"])])
    );
    assert_eq!(
        keys(TextKind::Markdown, "`\r\n\r\n[@ghost]\r\n\r\n`\r\n"),
        of(&[(3, 1, &["ghost"])])
    );
    assert_eq!(
        keys(TextKind::Markdown, "`\n  \n[@ghost]\n \n`\n"),
        of(&[(3, 1, &["ghost"])])
    );
}

#[test]
fn typst_strings_are_code_only_and_comments_never_hide_a_citation() {
    assert_eq!(
        keys(TextKind::Typst, "#cite(/* why */ <ghost>)\n"),
        of(&[(1, 1, &["ghost"])])
    );
    assert!(keys(TextKind::Typst, "#let note = \"@ghost\"\nText.\n").is_empty());
    assert_eq!(
        keys(TextKind::Typst, "#text(\"hi\") \"See @ghost\"\n"),
        of(&[(1, 18, &["ghost"])])
    );
    assert_eq!(
        keys(TextKind::Typst, "#figure([See @ghost], caption: \"@not\")\n"),
        of(&[(1, 14, &["ghost"])])
    );
}

#[test]
fn damaged_latex_and_unusual_delimiters_are_read_safely() {
    let read = scan(TextKind::Latex, "Fine \\cite{a}. \\cite[see", &|| false);
    assert_eq!(read.citations.len(), 1);
    assert_eq!(read.problems[0].kind, ScanProblem::Unclosed);
    assert_eq!(
        keys(TextKind::Latex, "\\verb§x§ \\cite{ghost}\n"),
        of(&[(1, 10, &["ghost"])])
    );
    let begins = "\\begin{".repeat(200_000);
    let _ = scan(TextKind::Latex, &begins, &|| false);
}

#[test]
fn typst_statements_strings_and_depth_follow_the_language() {
    assert_eq!(
        keys(TextKind::Typst, "#let x = 1; @ghost\n"),
        of(&[(1, 13, &["ghost"])])
    );
    assert!(keys(TextKind::Typst, "#text(\"#cite(<ghost>)\")\n").is_empty());
    let deep = format!("{}@ghost{}", "#box([".repeat(300), "])".repeat(300));
    assert!(!scan(TextKind::Typst, &deep, &|| false).complete());
    let verbatim = "\\begin{verbatim}\n😀😀 \\cite{hidden}\n\\end{verbatim} \\cite{shown}";
    assert_eq!(keys(TextKind::Latex, verbatim), of(&[(3, 16, &["shown"])]));
}

#[test]
fn a_typst_code_block_keeps_its_strings_until_it_closes() {
    assert!(keys(TextKind::Typst, r#"#let x = { let y = 1; "@ghost" };"#).is_empty());
    assert_eq!(
        keys(TextKind::Typst, "#let x = {\n  1\n}; then @ghost\n"),
        of(&[(3, 9, &["ghost"])])
    );
}

#[test]
fn typst_math_never_changes_code_depth() {
    assert_eq!(
        keys(TextKind::Typst, "#let x = $ \\{ $\n@ghost\n"),
        of(&[(2, 1, &["ghost"])])
    );
    assert!(keys(TextKind::Typst, "$ a @b $\n").is_empty());
    assert_eq!(
        keys(TextKind::Typst, "$ \"dollar: $\" $ @ghost\n"),
        of(&[(1, 17, &["ghost"])])
    );
}

#[test]
fn a_comment_inside_typst_math_holds_no_delimiter() {
    assert_eq!(
        keys(TextKind::Typst, "$ x /* \" */ $ @ghost\n"),
        of(&[(1, 15, &["ghost"])])
    );
}

#[test]
fn nested_comments_inside_typst_math_hold_no_delimiter() {
    assert_eq!(
        keys(TextKind::Typst, "$ x /* \" /* */ \" */ $ @ghost\n"),
        of(&[(1, 23, &["ghost"])])
    );
}

#[test]
fn a_quotation_just_before_a_citation_is_read_without_markup() {
    let quote = |kind, text: &str| -> Vec<Option<String>> {
        scan(kind, text, &|| false)
            .citations
            .into_iter()
            .map(|cited| cited.quote)
            .collect()
    };
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        quote(
            TextKind::Markdown,
            "Vale wrote \"lanterns *guide* the\nships\" [@vale2024, p. 12], \u{201c}curly words\u{201d} [@fen2023] and [@noor2026].\n"
        ),
        [some("lanterns guide the ships"), some("curly words"), None]
    );
    assert_eq!(
        quote(
            TextKind::Latex,
            "As ``lanterns \\emph{guide} ships''~\\cite[p.~12]{vale2024} and \\enquote{tides\\,turn} \\parencite{fen2023}.\n"
        ),
        [some("lanterns guide ships"), some("tides turn")]
    );
    assert_eq!(
        quote(
            TextKind::Typst,
            "\"Lanterns _guide_ ships\" @vale2024 and #cite(<fen2023>).\n"
        ),
        [some("Lanterns guide ships"), None]
    );
    // A quotation in an earlier paragraph is not this citation's.
    assert_eq!(quote(TextKind::Markdown, "\"Lanterns.\"\n\n[@vale2024]\n"), [None]);
}

#[test]
fn a_latex_postnote_is_the_locator_of_its_one_key() {
    let read = scan(
        TextKind::Latex,
        "\\cite[p.~12]{vale2024} \\parencite[see][ch.~3]{fen2023} \\cite[12]{a,b} \\cite[see]{c}\n",
        &|| false,
    );
    let locators: Vec<Option<String>> = read
        .citations
        .iter()
        .flat_map(|cited| &cited.cites)
        .map(|cite| {
            cite.locator
                .as_ref()
                .map(|locator| format!("{:?} {}", locator.term, locator.value))
        })
        .collect();
    assert_eq!(
        locators,
        [Some("Page 12".into()), Some("Chapter 3".into()), None, None, None]
    );
}

#[test]
fn a_typst_supplement_is_the_locator_of_its_one_key() {
    let read = scan(
        TextKind::Typst,
        "See @vale2024[p. 12] and #cite(<fen2023>, supplement: [ch. 3]) and #cite(<a>, <b>, supplement: [p. 4]) and @c[see].\n",
        &|| false,
    );
    let locators: Vec<(String, Option<String>)> = read
        .citations
        .iter()
        .flat_map(|cited| &cited.cites)
        .map(|cite| {
            (
                cite.key.clone(),
                cite.locator
                    .as_ref()
                    .map(|locator| format!("{:?} {}", locator.term, locator.value)),
            )
        })
        .collect();
    assert_eq!(
        locators,
        [
            ("vale2024".into(), Some("Page 12".into())),
            ("fen2023".into(), Some("Chapter 3".into())),
            ("a".into(), None),
            ("b".into(), None),
            ("c".into(), None)
        ]
    );
}

/// What each citation's place and end enclose, counted in characters.
fn spans(kind: TextKind, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    scan(kind, text, &|| false)
        .citations
        .into_iter()
        .map(|cited| {
            let end = cited.end.expect("a text citation has an end");
            assert_eq!(cited.place.line, end.line, "{cited:?}");
            lines[end.line - 1]
                .chars()
                .skip(cited.place.column - 1)
                .take(end.column - cited.place.column)
                .collect()
        })
        .collect()
}

#[test]
fn each_citation_ends_where_its_text_does_after_wide_characters() {
    assert_eq!(
        spans(
            TextKind::Markdown,
            "Lanterns 🏮 [see @vale2024, p. 4; @fen2023].\n北の灯 @vale2024 [ch. 2] glows.\n"
        ),
        ["[see @vale2024, p. 4; @fen2023]", "@vale2024 [ch. 2]"]
    );
    assert_eq!(
        spans(TextKind::Latex, "灯 🏮 \\textcite[p.~4]{vale2024} and \\cite{fen2023}."),
        ["\\textcite[p.~4]{vale2024}", "\\cite{fen2023}"]
    );
    assert_eq!(
        spans(TextKind::Typst, "灯 🏮 @vale2024[p. 4] and #cite(<fen2023>), @fen2023."),
        ["@vale2024[p. 4]", "#cite(<fen2023>)", "@fen2023"]
    );
}

#[test]
fn a_key_is_placed_where_it_is_cited_and_nowhere_else() {
    let cited = [
        (
            TextKind::Quarto,
            "vale-2024 说 [see vale-2024 in @vale-2024, p. 4; -@{vale-2024}], @fig-a `@vale-2024` @vale-2024.",
        ),
        (
            TextKind::Latex,
            "vale-2024 \\cite[see vale-2024]{fen, vale-2024} % \\cite{vale-2024}\n\\cites{vale-2024}{vale-2024}\\label{vale-2024}\\nocite{*}",
        ),
        (
            TextKind::Typst,
            "vale-2024 #cite(<vale-2024>, supplement: [vale-2024]) #cite(label(\"vale-2024\")) @vale-2024 // @vale-2024",
        ),
    ];
    for (kind, text) in cited {
        let places = super::keys(kind, text, &|| false).unwrap();
        let found: Vec<&str> = places
            .cited
            .into_iter()
            .map(|place| &text[place.range.unwrap()])
            .collect();
        let scanned: Vec<String> = keys(kind, text).into_iter().flat_map(|(_, _, keys)| keys).collect();
        assert_eq!(found, scanned);
        assert_eq!(found.iter().filter(|key| **key == "vale-2024").count(), 3, "{found:?}");
    }
    let escaped = "#cite(label(\"vale\\u{31}\"))";
    assert_eq!(keys(TextKind::Typst, escaped), of(&[(1, 1, &["vale1"])]));
    assert!(
        super::keys(TextKind::Typst, escaped, &|| false).unwrap().cited[0]
            .range
            .is_none()
    );
}

#[test]
fn a_percent_sign_in_a_latex_address_hides_no_citation() {
    for address in [
        r"\url{https://example.org/a%20b}",
        r"\url {https://example.org/{a}%20b}",
        r"\href[pdfnewwindow]{https://example.org/a%20b}{here}",
        r"\href[foo={a]b}]{https://example.org/a%20b}{here}",
        r"\href{https://example.org/\}%20b}{here}",
        r"\path{a%b}",
        r"\path|a%20b|",
        r"\url|https://example.org/a%20b|",
        // Nothing inside an address cites.
        r"\path{notes%20archive\cite{ghost}}",
        r"\path|\cite{ghost}|",
        r"\path-a\cite{ghost}-",
    ] {
        let text = format!("See {address} and \\cite{{vale}}. % \\cite{{fen}}");
        let found = keys(TextKind::Latex, &text);
        let found: Vec<_> = found.iter().map(|cited| &cited.2).collect();
        assert_eq!(found, [&["vale"]], "{address}");
    }
    // What a link shows is text, and the bare names start no address.
    for text in [
        r"\href{https://example.org/a%20b}{as \cite{vale} says}",
        r"\path (0,0) -- (1,1) node {\cite{vale}};",
        r"Use \url. See \cite{vale}. Then stop.",
        r"A \path-based way \cite{vale} is well-known.",
        r"\newcommand{\link}{\url} \cite{vale} {}",
    ] {
        assert_eq!(keys(TextKind::Latex, text).len(), 1, "{text}");
    }
    // Without its closing brace, a comment stays a comment.
    let open = "\\url{https://example.org/ % \\cite{vale}\n\n\\cite{fen}";
    assert_eq!(keys(TextKind::Latex, open), of(&[(3, 1, &["fen"])]));
    assert!(keys(TextKind::Latex, r"\urldef % \cite{vale}").is_empty());
}

#[test]
fn a_backslash_before_any_letter_is_read() {
    assert_eq!(
        keys(TextKind::Latex, "\\資料 \\é \\cite{vale} \\"),
        of(&[(1, 8, &["vale"])])
    );
}

#[test]
fn quarto_capitalizes_cross_references() {
    assert!(keys(TextKind::Quarto, "@Fig-map @Tbl-counts @Sec-methods").is_empty());
    assert_eq!(keys(TextKind::Quarto, "@FIG-map"), of(&[(1, 1, &["FIG-map"])]));
    assert_eq!(keys(TextKind::Markdown, "@Fig-map"), of(&[(1, 1, &["Fig-map"])]));
}

#[test]
fn latex_parameters_are_not_keys() {
    let text = r"\newcommand{\seealso}[1]{(see \cite{#1})}
\cite{prefix#9,actual,#0}";
    assert_eq!(keys(TextKind::Latex, text), of(&[(2, 1, &["actual", "#0"])]));
}

#[test]
fn underscore_emphasis_keeps_inner_underscores() {
    for kind in [TextKind::Markdown, TextKind::Quarto] {
        let quote = "“lanterns _guide_ the __ships__ and _夜 船_ at sea_port”";
        assert_eq!(
            quote_before(quote, quote.len(), kind).as_deref(),
            Some("lanterns guide the ships and 夜 船 at sea_port")
        );
    }
}

#[test]
fn cited_blocks_need_clear_boundaries() {
    use TextKind::*;
    for (kind, text) in [
        (Markdown, "> The tide\n> turns [@ebb]"),
        (Quarto, "> The tide turns\n[@ebb]"),
        (Markdown, "> The tide turns\n> -- Vale [@ebb]"),
        (Latex, r"\begin{quote}The tide turns \cite{ebb}\end{quote}"),
        (
            Latex,
            "\\begin{quotation}\nThe tide turns\n\\end{quotation}\n\\cite{ebb}",
        ),
        (
            Latex,
            r"\begin{displayquote}The tide turns\end{displayquote} \cite{ebb}",
        ),
        (Typst, "#quote(block: true)[The tide turns @ebb]"),
        (Typst, "#quote(block: true)[The tide turns]\n@ebb"),
    ] {
        let read = scan(kind, text, &|| false);
        assert_eq!(read.citations[0].quote.as_deref(), Some("The tide turns"), "{text}");
    }
    for text in [
        "> “The tide turns” [@ebb]",
        "> Vale wrote “The tide turns”\u{a0} [@ebb]",
        "> «The tide\n> turns» [@ebb]",
    ] {
        let read = scan(Markdown, text, &|| false);
        assert_eq!(read.citations.len(), 1);
        assert_eq!(read.citations[0].quote.as_deref(), Some("The tide turns"), "{text}");
    }
    let edited = scan(Typst, "#quote(block: true)[The tide[s] @ebb]", &|| false);
    assert_eq!(edited.citations[0].quote.as_deref(), Some("The tide[s]"));
    // Plain Office paragraphs still look only for quotation marks.
    let plain = "> The tide turns ";
    assert_eq!(quote_before(plain, plain.len(), Markdown), None);
    for (kind, text) in [
        (Markdown, "> The tide turns\n\n[@ebb]"),
        (Markdown, "> “The tide turns” in my view [@ebb]"),
        (Markdown, "> [!NOTE]\n> “The tide turns” [@ebb]"),
        (Markdown, "> **Note:** The tide turns [@ebb]"),
        (Markdown, "> [!NOTE]\n> The tide turns [@ebb]"),
        (Quarto, "> The tide [@ebb] turns"),
        (Quarto, "::: {.callout-note}\n> The tide turns [@ebb]\n:::"),
        (Typst, "#quote(block: true)[The tide turns] Some prose [unrelated] @ebb"),
        (Latex, r"\begin{quote}The tide turns\end{quote}"),
        (Latex, r"\begin{quote}The tide turns \cite{ebb} and returns\end{quote}"),
        (Typst, "#quote(block: false)[The tide turns] @ebb"),
        (Typst, "#quote(block: true)[The tide turns]\n\n@ebb"),
    ] {
        assert!(
            scan(kind, text, &|| false).citations.iter().all(|c| c.quote.is_none()),
            "{text}"
        );
    }
}

#[test]
fn printed_page_labels_survive_markdown_and_latex_postnotes() {
    for pages in ["A-3", "A-3–A-4", "S-12", "S12–S13", "xii–xiii", "1204–1205", "12-15"] {
        for (kind, text) in [
            (TextKind::Markdown, format!("See [@atlas, pp. {pages}].")),
            (TextKind::Latex, format!(r"See \cite[pp.~{pages}]{{atlas}}.")),
        ] {
            let read = scan(kind, &text, &|| false);
            let cite = &read.citations[0].cites[0];
            assert_eq!(cite.locator.as_ref().map(|l| l.value.as_str()), Some(pages), "{text}");
            assert!(cite.suffix.is_empty());
        }
    }
    assert!(!crate::locator::prefixed_page("12-15"));
}

#[test]
fn a_page_changes_only_where_the_citation_then_reads_as_that_page() {
    use TextKind::*;
    let changed = |kind, text: &str, first, last| {
        let read = scan(kind, text, &|| false);
        let pages = NewPages { first, last };
        let (range, written, _) = page_replacement(kind, text, &read.citations[0], &pages, &|| false)?;
        Some(format!("{}{written}{}", &text[..range.start], &text[range.end..]))
    };
    for (kind, text, first, last, wanted) in [
        (Markdown, "[@lamp5, p. 5]", "7", None, "[@lamp5, p. 7]"),
        (
            Markdown,
            "[see 5 @lamp, p. 5, his 5]",
            "7",
            None,
            "[see 5 @lamp, p. 7, his 5]",
        ),
        (Markdown, "[@lamp, p. 5]", "7", Some("8"), "[@lamp, p. 7-8]"),
        (
            Markdown,
            "[@lamp, pp. 386–7]",
            "390",
            Some("391"),
            "[@lamp, pp. 390–391]",
        ),
        (Markdown, "[@lamp, p. A-3]", "A-5", None, "[@lamp, p. A-5]"),
        (Quarto, "@lamp [p. 5]", "7", None, "@lamp [p. 7]"),
        (Latex, r"\cite[p.~5]{lamp:5}", "7", None, r"\cite[p.~7]{lamp:5}"),
        (Latex, r"\cite[5]{lamp}", "7", Some("8"), r"\cite[7--8]{lamp}"),
        (
            Latex,
            r"\cite[see][pp.~5--6]{lamp}",
            "7",
            Some("8"),
            r"\cite[see][pp.~7--8]{lamp}",
        ),
        (Typst, "@lamp5[p. 5]", "7", None, "@lamp5[p. 7]"),
    ] {
        assert_eq!(changed(kind, text, first, last).as_deref(), Some(wanted), "{text}");
    }
    for (text, first, last) in [
        // A list, an open range, a range for one page and several references.
        ("[@lamp, pp. 5, 9]", "7", None),
        ("[@lamp, p. 12f]", "14", None),
        ("[@lamp, pp. 5-6]", "7", None),
        ("[@lamp, p. 5; @reed, p. 5]", "7", None),
    ] {
        assert_eq!(changed(Markdown, text, first, last), None, "{text}");
    }
}

#[test]
fn a_page_changes_only_where_both_ranges_have_the_same_known_span() {
    for (old, first, last, allowed) in [
        ("5–9", "15", "16", false),
        ("5–6", "15", "19", false),
        ("5–9", "15", "19", true),
        ("386–7", "390", "392", false),
        ("1001–09", "1011", "1019", true),
        ("xii–xiv", "xv", "xvi", false),
        ("xii–xiv", "xv", "xvii", true),
        ("xii–14", "15", "17", false),
        ("9–5", "19", "15", false),
        ("A-3–A-4", "15", "16", false),
        ("5–6", "S12", "S13", false),
    ] {
        let text = format!("[@lamp, pp. {old}]");
        let read = scan(TextKind::Markdown, &text, &|| false);
        let pages = NewPages {
            first,
            last: Some(last),
        };
        let edit = page_replacement(TextKind::Markdown, &text, &read.citations[0], &pages, &|| false);
        assert_eq!(edit.is_some(), allowed, "{old} to {first}–{last}");
    }
}

#[test]
fn places_lead_back_to_their_bytes() {
    let text = "É [@one].\r\n\r\n“Été” [@two]";
    let read = scan(TextKind::Markdown, text, &|| false);
    let mut places = Places::new(text);
    for (cited, wanted) in read.citations.iter().zip(["[@one]", "[@two]"]) {
        let start = places.offset(cited.place).unwrap();
        let end = places.offset(cited.end.unwrap()).unwrap();
        assert_eq!(&text[start..end], wanted);
    }
    let nowhere = Place {
        aside: false,
        line: 1,
        column: 90,
    };
    assert_eq!(places.offset(nowhere), None);
}

#[test]
fn marks_are_read_from_prose_only() {
    let marks = |kind, text: &str| -> Vec<(usize, String)> {
        let read = scan(kind, text, &|| false);
        for mark in &read.marks {
            let (range, words) = left_mark_at(text, mark.place).unwrap();
            assert!(text[range].ends_with(']') && words == mark.words);
        }
        (read.marks.into_iter())
            .map(|mark| (mark.place.line, mark.words))
            .collect()
    };
    let markdown = "Été [cite: Rivera, p. 4] and [@key].\n`[cite: code]` \\[cite: kept] <!-- [cite: hidden] -->\n\n[Cite:]\n[cite: @key] [cite: open\n";
    assert_eq!(
        marks(TextKind::Markdown, markdown),
        [(1, "Rivera, p. 4".to_owned()), (4, String::new())]
    );
    let latex = "One [cite: Vale; Moss] % [cite: hidden]\n\\begin{verbatim}\n[cite: code]\n\\end{verbatim}\n";
    assert_eq!(marks(TextKind::Latex, latex), [(1, "Vale; Moss".to_owned())]);
    let typst = "= Title\nOne [cite: Vale] // [cite: hidden]\n";
    assert_eq!(marks(TextKind::Typst, typst), [(2, "Vale".to_owned())]);
}

#[test]
fn a_bibliography_name_is_read_from_the_same_commands_as_the_citations() {
    let text = "% \\bibliography{old}\n\\\\bibliography{no}\n\\url{a\\bibliography{b}}\n\
        \\bibliographystyle{plain}\n\\bibliography{refs,%\n  more%\n}\n";
    assert_eq!(
        latex(text).bibliography,
        [Ok("refs.bib".to_owned()), Ok("more.bib".to_owned())]
    );
    // TeX goes on with a name after a comment, and a later refusal quotes the right line.
    assert_eq!(
        latex("% note\n\\addbibresource{re% why\n  fs.bib}\n\\addbibresource[location=remote]{x}").bibliography,
        [
            Ok("refs.bib".to_owned()),
            Err("\\addbibresource[location=remote]{x}".to_owned())
        ]
    );
}

#[test]
fn latex_dialect_resources_and_style_use_active_commands_only() {
    let sample = r"\verb|\usepackage{biblatex}| % \autocite{a}
\begin{verbatim}\addbibresource{bad}\cite{b}\end{verbatim}
\citep *[p. 9]{ignored}\citep*[p. 3]{real}\end{document}\usepackage{biblatex}";
    let facts = latex(sample);
    assert!(!facts.biblatex && facts.bibliography.is_empty());
    assert_eq!(facts.command(), ("natbib", "citep"));
    let scan = scan(
        TextKind::Latex,
        "\\input{ch% join\n apter}\\end%\n{document}\\input{late}",
        &|| false,
    );
    assert_eq!(scan.unread_files, ["chapter"]);
    for text in [
        r"\% \usepackage[backend=biber]
        {other,biblatex}",
        r"\RequirePackage{biblatex-chicago}",
        r"\addbibresource[location=remote]{bad}",
    ] {
        assert!(latex(text).biblatex);
    }
    assert!(!latex(r"\usepackage{biblatex").biblatex);
    assert!(!latex(r"\usepackageExample{biblatex}").biblatex);
}

#[test]
fn a_comment_can_split_a_latex_key_but_a_rename_must_not_erase_it() {
    let text = "\\cite{val% manuscript note, not another key\n  e2024,reef}";
    let read = super::keys(TextKind::Latex, text, &|| false).unwrap();
    assert_eq!(read.cited.len(), 2);
    assert_eq!(read.cited[0].value, "vale2024");
    assert!(read.cited[0].range.is_none());
    assert_eq!(&text[read.cited[1].range.clone().unwrap()], "reef");
    let mut work = Work::new(2048, &|| false);
    let pasted = super::super::read::citation(text, &mut work).unwrap().unwrap();
    assert_eq!(pasted.keys, ["vale2024", "reef"]);
}

#[test]
fn pasted_latex_and_manuscript_keys_agree() {
    for text in [
        r"\citep*[see][p.~3]{one,two}",
        r"\citetalias{one}",
        r"\citepalias{two}",
        r"\autocites(pre)(post){a}[p. 3]{b}",
        r"\volcite{3}[4]{c}",
        r"\cite{#1,*}",
        r"\cite[see]% why
{d}",
    ] {
        let mut work = Work::new(2048, &|| false);
        let pasted = super::super::read::citation(text, &mut work).unwrap().unwrap();
        let doc = scan(TextKind::Latex, text, &|| false);
        let keys = doc.citations.iter().flat_map(|c| c.cites.iter().map(|k| &*k.key));
        assert_eq!(pasted.keys, keys.collect::<Vec<_>>(), "{text}");
    }
    // Copied text can stop inside the braces. In a document that citation is damaged.
    let mut work = Work::new(2048, &|| false);
    let half = super::super::read::citation(r"\cite{one, two", &mut work)
        .unwrap()
        .unwrap();
    assert_eq!(half.keys, ["one", "two"]);
    assert!(scan(TextKind::Latex, r"\cite{one, two", &|| false).citations.is_empty());
}
