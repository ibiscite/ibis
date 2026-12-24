//! Org, MyST, MultiMarkdown, AsciiDoc, ConTeXt, Jupyter, Jekyll Scholar and Cite as You
//! Write JSON render from the shared request, with typed losses (#1207).
#![cfg(test)]
use ibis_core::contract::*;
use ibis_core::syntax;

fn seed() -> GoldenCase {
    serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json")).unwrap()
}

fn plain(text: &str) -> RichText {
    vec![TextRun {
        text: text.into(),
        ..TextRun::default()
    }]
}

fn locator(term: LocatorTerm, value: &str) -> Option<Locator> {
    Some(Locator {
        term,
        value: value.into(),
    })
}

fn render(syntax: &str, change: impl FnOnce(&mut CitationRequest)) -> CitationResult {
    let mut case = seed();
    case.request.output = OutputSpec::Key {
        syntax: syntax.into(),
        command: None,
    };
    change(&mut case.request);
    syntax::cite(&case.library, &case.request).unwrap()
}

fn two(request: &mut CitationRequest) {
    request.items.push(request.items[0].clone());
}

fn noted(request: &mut CitationRequest) {
    let item = &mut request.items[0];
    item.prefix = plain("see");
    item.locator = locator(LocatorTerm::Page, "12-14");
    item.suffix = plain("emphasis added");
}

fn fields(result: &CitationResult) -> Vec<LossField> {
    result.losses.iter().map(|loss| loss.field).collect()
}

#[test]
fn every_new_syntax_renders_one_plain_reference() {
    for (syntax, expected) in [
        ("org-cite", "[cite:@Example2026]"),
        ("myst", "{cite:p}`Example2026`"),
        ("multi-markdown", "[#Example2026][]"),
        ("ascii-doc", "cite:[Example2026]"),
        ("jupyter", "<cite data-cite=\"Example2026\">Example2026</cite>"),
        ("jekyll-scholar", "{% cite Example2026 %}"),
        ("cayw-json", r#"[{"citationKey":"Example2026"}]"#),
        ("wiki-link", "[[@Example2026]]"),
    ] {
        let result = render(syntax, |_| {});
        assert_eq!(result.text, expected, "{syntax:?}");
        assert!(result.losses.is_empty(), "{syntax:?}");
        assert!(result.copy_content(1).is_some(), "{syntax:?}");
    }
}

#[test]
fn notes_go_where_each_syntax_carries_them_and_the_rest_are_losses() {
    use LossField::{Prefix, Suffix};
    for (syntax, expected, lost) in [
        ("org-cite", "[cite:see @Example2026, pp. 12–14, emphasis added]", vec![]),
        (
            "myst",
            "{cite:p}`Example2026`",
            vec![LossField::Locator, Prefix, Suffix],
        ),
        (
            "multi-markdown",
            "[pp. 12–14, emphasis added][#Example2026]",
            vec![Prefix],
        ),
        ("ascii-doc", "cite:[Example2026(12–14)]", vec![Prefix, Suffix]),
        (
            "jekyll-scholar",
            "{% cite Example2026 --locator 12-14 %}",
            vec![Prefix, Suffix],
        ),
        (
            "cayw-json",
            r#"[{"citationKey":"Example2026","label":"page","locator":"12-14","prefix":"see","suffix":"emphasis added"}]"#,
            vec![],
        ),
    ] {
        let result = render(syntax, noted);
        assert_eq!(result.text, expected, "{syntax:?}");
        assert_eq!(fields(&result), lost, "{syntax:?}");
    }
}

#[test]
fn org_and_myst_forms_use_their_own_styles() {
    for (form, expected) in [
        (CitationForm::Narrative, "[cite/t:@Example2026]"),
        (CitationForm::AuthorOnly, "[cite/a:@Example2026]"),
        (CitationForm::YearOnly, "[cite/na:@Example2026]"),
    ] {
        assert_eq!(render("org-cite", |r| r.form = form).text, expected);
        let refused = render("org-cite", |r| {
            r.form = form;
            two(r);
        });
        assert!(
            refused.copy_content(2).is_none(),
            "{form:?} applies to the whole Org citation"
        );
    }
    let suppressed = render("org-cite", |r| r.items[0].suppress_author = true);
    assert_eq!(suppressed.text, "[cite/na:@Example2026]");
    let narrative = render("myst", |r| {
        r.form = CitationForm::Narrative;
        two(r);
    });
    assert_eq!(narrative.text, "{cite:t}`Example2026,Example2026`");
    assert!(
        render("myst", |r| r.form = CitationForm::YearOnly)
            .copy_content(1)
            .is_none()
    );
}

#[test]
fn text_a_syntax_would_read_as_markup_is_a_typed_loss_never_markup() {
    for hostile in [
        "see /this/ one",
        "a_b",
        "x^2",
        "a -- b",
        "wait...",
        "@other",
        "a; b",
        "[[link]]",
        "\\alpha",
        "$x$",
        "*bold*",
        "<<target>>",
    ] {
        let result = render("org-cite", |r| r.items[0].prefix = plain(hostile));
        assert_eq!(result.text, "[cite:@Example2026]", "{hostile}");
        assert_eq!(fields(&result), [LossField::Prefix], "{hostile}");
    }
    for safe in ["and/or", "cf. a+b", "1=1 ok", "l'été (2)"] {
        let result = render("org-cite", |r| r.items[0].prefix = plain(safe));
        assert_eq!(result.text, format!("[cite:{safe} @Example2026]"));
        assert!(result.losses.is_empty(), "{safe}");
    }
    for hostile in ["a [b]", "*x*", "it's", "\"q\"", "a -- b", "<b>", "x & y"] {
        let result = render("multi-markdown", |r| r.items[0].suffix = plain(hostile));
        assert_eq!(result.text, "[#Example2026][]", "{hostile}");
        assert_eq!(fields(&result), [LossField::Suffix], "{hostile}");
    }
}

#[test]
fn styled_affixes_flatten_with_a_rich_text_loss() {
    let result = render("cayw-json", |r| {
        r.items[0].prefix = vec![TextRun {
            text: "see".into(),
            italic: true,
            ..TextRun::default()
        }];
    });
    assert_eq!(result.text, r#"[{"citationKey":"Example2026","prefix":"see"}]"#);
    assert_eq!(fields(&result), [LossField::RichText]);
}

#[test]
fn keys_and_locators_a_syntax_cannot_hold_are_refused() {
    let mut case = seed();
    let library = |key: &str| {
        let mut objects: Vec<_> = case.library.objects().iter().map(|item| item.object.clone()).collect();
        let LibraryObject::Record(record) = &mut objects[0] else {
            panic!("synthetic seed record");
        };
        record.citation_keys[0].value = key.into();
        Snapshot::new(objects).unwrap()
    };
    for (syntax, key) in [
        ("myst", "a`b"),
        ("multi-markdown", "a]b"),
        ("wiki-link", "a|b"),
        ("wiki-link", "a#b"),
        ("wiki-link", "a b"),
        ("ascii-doc", "a(b"),
        ("jekyll-scholar", "-flag"),
        ("jekyll-scholar", "50%off"),
        ("org-cite", "a;b"),
        ("org-cite", "a,b"),
        ("org-cite", "a\"b"),
        ("org-cite", "a\\b"),
        ("org-cite", "a=b"),
    ] {
        let snapshot = library(key);
        case.request.output = OutputSpec::Key {
            syntax: syntax.into(),
            command: None,
        };
        let result = syntax::cite(&snapshot, &case.request).unwrap();
        assert_eq!(
            result.outcomes,
            [ItemOutcome::Refused {
                item: 0,
                error: CitationError::InvalidKey
            }],
            "{syntax:?} {key}"
        );
    }
    let jupyter = {
        let snapshot = library("a\"b<c>&'");
        case.request.output = OutputSpec::Key {
            syntax: "jupyter".into(),
            command: None,
        };
        syntax::cite(&snapshot, &case.request).unwrap()
    };
    assert_eq!(
        jupyter.text,
        "<cite data-cite=\"a&quot;b&lt;c&gt;&amp;&#39;\">a&quot;b&lt;c&gt;&amp;&#39;</cite>"
    );
    for (syntax, value) in [
        ("ascii-doc", "1(2)"),
        ("jekyll-scholar", "12 14"),
        ("org-cite", "a_b"),
        ("multi-markdown", "[3]"),
    ] {
        let result = render(syntax, |r| r.items[0].locator = locator(LocatorTerm::Page, value));
        assert_eq!(
            result.outcomes,
            [ItemOutcome::Refused {
                item: 0,
                error: CitationError::InvalidLocator
            }],
            "{syntax:?} {value}"
        );
    }
}

#[test]
fn pandoc_reads_org_citations_as_the_same_picks() {
    use std::io::Write;
    let available = std::process::Command::new("pandoc")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !available {
        // GitHub's Linux job installs it; its Mac has none.
        let required = cfg!(target_os = "linux") && std::env::var_os("CI").is_some();
        assert!(!required, "pandoc is missing on GitHub");
        return;
    }
    let result = render("org-cite", |r| {
        noted(r);
        two(r);
        r.items[1].prefix = plain("and/or cf.");
    });
    let mut child = std::process::Command::new("pandoc")
        .args(["-f", "org", "-t", "json"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(result.text.as_bytes()).unwrap();
    let ast: serde_json::Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    let cite = &ast["blocks"][0]["c"][0];
    assert_eq!(cite["t"], "Cite", "{}", result.text);
    let citations = cite["c"][0].as_array().unwrap();
    assert_eq!(citations.len(), 2, "{}", result.text);
    let text = |value: &serde_json::Value| {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|inline| match inline["t"].as_str() {
                Some("Str") => inline["c"].as_str().unwrap().to_string(),
                _ => " ".into(),
            })
            .collect::<String>()
    };
    assert_eq!(citations[0]["citationId"], "Example2026");
    assert_eq!(text(&citations[0]["citationPrefix"]), "see");
    assert_eq!(
        text(&citations[0]["citationSuffix"]).trim(),
        ", pp. 12–14, emphasis added"
    );
    assert_eq!(text(&citations[1]["citationPrefix"]), "and/or cf.");
}

#[test]
fn bare_pandoc_drops_brackets_only_when_nothing_needs_them() {
    let bare = |change: fn(&mut CitationRequest)| {
        let mut case = seed();
        case.request.output = OutputSpec::Key {
            syntax: "pandoc".into(),
            command: Some("bare".into()),
        };
        change(&mut case.request);
        syntax::cite(&case.library, &case.request).unwrap()
    };
    let plain = render("pandoc", |_| {});
    let one = bare(|_| {});
    assert_eq!(
        format!("[{}]", one.text),
        plain.text,
        "the same citation without its brackets"
    );
    assert!(!one.text.starts_with('['), "{}", one.text);
    let both = bare(two);
    assert!(both.text.contains("; ") && !both.text.starts_with('['), "{}", both.text);
    // A locator, prefix or suffix means something only inside brackets.
    let noted_bare = bare(noted);
    assert_eq!(noted_bare.text, render("pandoc", noted).text);
    assert!(noted_bare.losses.is_empty());
}

#[test]
fn context_writes_its_cite_command_in_every_form_it_has() {
    let form = |form| render("context", |r| r.form = form).text;
    assert_eq!(form(CitationForm::Normal), "\\cite[Example2026]");
    assert_eq!(
        form(CitationForm::AuthorOnly),
        "\\cite[alternative=author][Example2026]"
    );
    assert_eq!(form(CitationForm::YearOnly), "\\cite[alternative=year][Example2026]");
    assert_eq!(form(CitationForm::Full), "\\cite[alternative=entry][Example2026]");
    let mut case = seed();
    case.request.output = OutputSpec::Key {
        syntax: "context".into(),
        command: None,
    };
    case.request.form = CitationForm::Narrative;
    let refused = syntax::cite(&case.library, &case.request).unwrap();
    assert_eq!(
        refused.outcomes,
        [ItemOutcome::Refused {
            item: 0,
            error: CitationError::UnsupportedForm
        }]
    );
}
