//! The words every front end shows for what the engine reports (#1675).
//!
//! The engine returns codes and arguments; this one catalogue,
//! `locales/en-US.ftl` at the repository root, words them for the command
//! line, agents (MCP) and the app, which also reads its own interface text
//! from it. A message's value is the sentence everyone reads; its `.cli`,
//! `.agent` and `.app` attributes say what to do next where that differs.
//! Ids come from the codes' wire names: `ErrorCode::SourceUnavailable` is
//! `error-source-unavailable`.
use fluent_bundle::{FluentArgs, FluentResource, FluentValue, concurrent::FluentBundle};
use ibis_core::contract::write::{Became, Claim};
use ibis_core::contract::{EngineError, ErrorCode, Language};
use ibis_core::pseudo::Pseudo;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub mod parity;
#[cfg(test)]
pub(crate) mod record;

/// The English catalogue, as it is bundled into every build: the source every
/// translation follows message for message, and the one beneath each of them.
pub const SOURCE: &str = source(Language::English);

/// A language's catalogue, bundled into every build.
pub const fn source(language: Language) -> &'static str {
    match language {
        Language::English => include_str!(concat!(env!("OUT_DIR"), "/words/en-US.ftl")),
        Language::Arabic => include_str!(concat!(env!("OUT_DIR"), "/words/ar.ftl")),
        Language::ChineseSimplified => include_str!(concat!(env!("OUT_DIR"), "/words/zh-Hans.ftl")),
        Language::Spanish => include_str!(concat!(env!("OUT_DIR"), "/words/es.ftl")),
        Language::Japanese => include_str!(concat!(env!("OUT_DIR"), "/words/ja.ftl")),
    }
}

static CURRENT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Speak this language for the rest of the process. The app calls it once at
/// start; the command line and MCP never do, so they stay English.
pub fn use_language(language: Language) {
    let index = Language::ALL
        .iter()
        .position(|each| *each == language)
        .unwrap_or_default();
    CURRENT.store(
        u8::try_from(index).unwrap_or_default(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Which way this process's interface runs: its language's direction, or a
/// pseudo-language's in a review build, so `ar-XB` mirrors every shell.
pub fn direction() -> ibis_core::contract::Direction {
    direction_in(language())
}

/// Which way `language` runs here, or a pseudo-language's way in its place.
pub fn direction_in(language: Language) -> ibis_core::contract::Direction {
    pseudo().map_or_else(|| language.direction(), Pseudo::direction)
}

thread_local! {
    /// The language of the request this thread is answering, over the process's.
    static SPEAKING: std::cell::Cell<Option<Language>> = const { std::cell::Cell::new(None) };
}

/// The language this thread speaks: the request's it is answering, else the
/// process's.
pub fn language() -> Language {
    SPEAKING.with(std::cell::Cell::get).unwrap_or_else(|| {
        Language::ALL
            .get(usize::from(CURRENT.load(std::sync::atomic::Ordering::Relaxed)))
            .copied()
            .unwrap_or_default()
    })
}

/// Speak `language` on this thread until the guard drops, as one engine
/// answers shells in different languages. Work sent to another thread takes
/// its language with it explicitly.
#[must_use = "the language holds only while the guard lives"]
pub fn speak(language: Language) -> Speaking {
    Speaking(SPEAKING.with(|speaking| speaking.replace(Some(language))))
}

/// `work` to run on another thread in this thread's language, so a worker a
/// request starts words its results as the request would.
pub fn carried<T>(work: impl FnOnce() -> T) -> impl FnOnce() -> T {
    let language = language();
    #[cfg(test)]
    let awake = crate::resting::awake();
    move || {
        let _speaking = speak(language);
        #[cfg(test)]
        crate::resting::set_awake(awake);
        work()
    }
}

static PSEUDO: OnceLock<Option<Pseudo>> = OnceLock::new();

/// Speak `en-XA` in this test's process: nextest gives each test its own.
#[cfg(test)]
pub(crate) fn accent() {
    let chosen = *PSEUDO.get_or_init(|| Some(Pseudo::Accented));
    assert_eq!(chosen, Some(Pseudo::Accented), "something spoke before the test chose");
}

/// The texts of a reply that hold a plain English sentence after [`accent`]:
/// every word from the catalogue comes out accented, so these skipped it.
/// `own` are the words of the test's own data.
#[cfg(test)]
pub(crate) fn unspoken(reply: &serde_json::Value, own: &[&str]) -> Vec<String> {
    match reply {
        serde_json::Value::Array(all) => all.iter().flat_map(|one| unspoken(one, own)).collect(),
        serde_json::Value::Object(all) => all.values().flat_map(|one| unspoken(one, own)).collect(),
        serde_json::Value::String(text) => {
            let rest = own.iter().fold(text.clone(), |rest, own| rest.replace(own, ""));
            let plain = rest
                .split_whitespace()
                .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
                .filter(|word| word.len() > 1 && word.bytes().all(|byte| byte.is_ascii_alphabetic()));
            if plain.count() > 1 {
                vec![text.clone()]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

/// Restores the thread's earlier language when it drops.
pub struct Speaking(Option<Language>);

impl Drop for Speaking {
    fn drop(&mut self) {
        SPEAKING.with(|speaking| speaking.set(self.0));
    }
}

/// Who reads a message, for the attribute that tells them what to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Someone at a terminal, with the command line's options.
    Cli,
    /// An AI agent calling MCP tools.
    Agent,
    /// Someone in the app's picker or Settings.
    App,
}

impl Audience {
    const fn attribute(self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::Agent => "agent",
            Self::App => "app",
        }
    }
}

/// The groups of engine codes, each a message per code.
pub const GROUPS: [&str; 10] = [
    "error",
    "reason",
    "problem",
    "warning",
    "source-warning",
    "loss",
    "notice",
    "form",
    "cause",
    "refusal",
];

/// Whether arguments are set apart with Unicode's first-strong isolate
/// marks, U+2068 and U+2069, so a right-to-left title in a left-to-right
/// sentence, or the other way round, keeps its own order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marks {
    /// Terminals, agents, files and anything copied read plain text.
    Plain,
    /// The interface: each argument with a letter in it, except one the
    /// message selects on. Numbers and the engine's own keys stay as they are.
    Isolated,
}

/// U+2068 FIRST STRONG ISOLATE and U+2069 POP DIRECTIONAL ISOLATE.
const ISOLATE: (char, char) = ('\u{2068}', '\u{2069}');

/// U+200F RIGHT-TO-LEFT MARK.
const RIGHT_TO_LEFT: char = '\u{200F}';

/// A right-to-left sentence that starts with a left-to-right name (`Word`),
/// opened with a mark. A label takes its direction from its first letter, so
/// without one its words and full stop would run the wrong way.
fn opened(language: Language, text: String) -> String {
    use unicode_bidi::{BidiClass, Direction, bidi_class, get_base_direction};
    if language.direction() == ibis_core::contract::Direction::RightToLeft
        && get_base_direction(text.as_str()) == Direction::Ltr
        && text
            .chars()
            .any(|c| matches!(bidi_class(c), BidiClass::R | BidiClass::AL))
    {
        format!("{RIGHT_TO_LEFT}{text}")
    } else {
        text
    }
}

/// Interface text without its direction marks, for what is copied or pasted
/// and for a check of its wording.
pub fn unmarked(text: &str) -> String {
    text.chars()
        .filter(|c| ![ISOLATE.0, ISOLATE.1, RIGHT_TO_LEFT].contains(c))
        .collect()
}

/// What a search made of a word it could not use as a filter, for a terminal
/// or an agent.
pub fn query_issue(issue: &ibis_core::search::query::QueryIssue, token: &str) -> String {
    let id = id("picker-query", issue.reason);
    text(&id, None, &[("token", token)]).unwrap_or(id)
}

fn bundle_in(language: Language) -> &'static FluentBundle<FluentResource> {
    static BUNDLES: [OnceLock<FluentBundle<FluentResource>>; Language::ALL.len()] =
        [const { OnceLock::new() }; Language::ALL.len()];
    let index = Language::ALL
        .iter()
        .position(|each| *each == language)
        .unwrap_or_default();
    BUNDLES[index].get_or_init(|| new_bundle(source(language), language))
}

fn new_bundle(source: &str, language: Language) -> FluentBundle<FluentResource> {
    // A message that does not parse is left out, so English says it.
    let resource = FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, _)| resource);
    let tag: unic_langid::LanguageIdentifier = language.tag().parse().unwrap_or_default();
    let mut bundle = FluentBundle::new_concurrent(vec![tag]);
    // Fluent would isolate every placeable, numbers too. [`format_in`]
    // isolates only the interface's arguments that carry letters.
    bundle.set_use_isolating(false);
    // A duplicate id keeps the first; the catalogue tests refuse both.
    let _ = bundle.add_resource(resource);
    bundle
}

/// The bundle that says `id` in this language: its own when it has the
/// message, else English's, with English plural rules. A
/// message falls back whole, so a translated sentence never carries an
/// English fix. `.cli` and `.agent` are English's alone.
fn bundle_for(language: Language, id: &str, attribute: Option<&str>) -> &'static FluentBundle<FluentResource> {
    let own = pseudo().map_or_else(|| bundle_in(language), pseudo_bundle);
    choose(own, bundle_in(Language::English), id, attribute)
}

/// The language whose plural rules format `id` in `language`: its own, or
/// English where it lacks the message or a pseudo-language stands in.
pub(crate) fn rules_language(language: Language, id: &str) -> Language {
    if pseudo().is_none() && bundle_in(language).has_message(id) {
        language
    } else {
        Language::English
    }
}

/// The pseudo-language this process speaks in place of every language, from
/// [`ibis_core::pseudo::VARIABLE`] in a debug build: a review aid that never
/// ships.
fn pseudo() -> Option<Pseudo> {
    // Review builds only: a release never reads it.
    if !cfg!(debug_assertions) {
        return None;
    }
    *PSEUDO.get_or_init(|| {
        std::env::var(ibis_core::pseudo::VARIABLE)
            .ok()
            .and_then(|tag| Pseudo::from_tag(&tag))
    })
}

/// English rewritten in a pseudo-language, with English plural rules. Only
/// pattern text changes: names, titles and counts read as they are.
fn pseudo_bundle(pseudo: Pseudo) -> &'static FluentBundle<FluentResource> {
    static BUNDLES: [OnceLock<FluentBundle<FluentResource>>; Pseudo::ALL.len()] =
        [const { OnceLock::new() }; Pseudo::ALL.len()];
    let index = Pseudo::ALL.iter().position(|each| *each == pseudo).unwrap_or_default();
    BUNDLES[index].get_or_init(|| {
        let mut bundle = new_bundle(SOURCE, Language::English);
        bundle.set_transform(Some(pseudo.transform()));
        bundle
    })
}

fn choose<'b>(
    own: &'b FluentBundle<FluentResource>,
    english: &'b FluentBundle<FluentResource>,
    id: &str,
    attribute: Option<&str>,
) -> &'b FluentBundle<FluentResource> {
    let english_only = matches!(attribute, Some("cli" | "agent" | "cli-form" | "cli-options"));
    if !english_only && own.has_message(id) {
        own
    } else {
        english
    }
}

/// The id of a code in its group: `id("error", ErrorCode::NotFound)` is `error-not-found`.
pub fn id(group: &str, code: impl Serialize) -> String {
    let name = ibis_core::contract::wire_name(code);
    format!("{group}-{name}")
}

/// A message's value, or its attribute, with these arguments. A missing
/// message reads as its id, which the catalogue test makes impossible.
pub fn text(id: &str, attribute: Option<&str>, args: &[(&str, &str)]) -> Option<String> {
    text_in(language(), id, attribute, args)
}

/// [`text`] in a given language, whatever this process speaks.
pub fn text_in(language: Language, id: &str, attribute: Option<&str>, args: &[(&str, &str)]) -> Option<String> {
    marked_in(language, id, attribute, args, Marks::Plain)
}

fn marked_in(
    language: Language,
    id: &str,
    attribute: Option<&str>,
    args: &[(&str, &str)],
    marks: Marks,
) -> Option<String> {
    let mut values = FluentArgs::new();
    for (name, value) in args {
        values.set(*name, FluentValue::from(*value));
    }
    format_in(language, id, attribute, &values, marks)
}

/// One of the app's own sentences, in a language or, with `None`, the one this
/// process speaks, its arguments isolated as [`Marks::Isolated`] says. The
/// lookup the interface uses; a missing message reads as its id, which the
/// catalogue test makes impossible. Text for a terminal, an agent or a file
/// is [`text`].
pub fn say(language: impl Into<Option<Language>>, id: &str, args: &[(&str, &str)]) -> String {
    let language = language.into().unwrap_or_else(self::language);
    said(language, id, args).unwrap_or_else(|| id.to_owned())
}

/// [`say`], or `None` for a message the catalogue lacks.
pub(crate) fn said(language: Language, id: &str, args: &[(&str, &str)]) -> Option<String> {
    marked_in(language, id, None, args, Marks::Isolated)
}

/// [`text`] with numeric `counts`, so Fluent applies the language's plural
/// categories to them.
pub fn counted(id: &str, args: &[(&str, &str)], counts: &[(&str, usize)]) -> Option<String> {
    counted_with_marks(language(), id, args, counts, Marks::Plain)
}

/// Where the PDFs stay that a change saved, once it is undone. `pdfs` are from
/// the folder of the `.bib`. Plain text without a language, as [`counted`] gives.
fn pdfs_stay(language: Option<Language>, pdfs: &[String]) -> Option<String> {
    let first = pdfs.first()?;
    let of = |file: &str| file.rfind(['/', '\\']).map(|at| file[..at].to_owned());
    let folder = of(first);
    let place = match &folder {
        _ if pdfs.iter().any(|file| of(file) != folder) => "folders",
        Some(_) => "folder",
        None => "beside",
    };
    let args = [
        ("file", first.as_str()),
        ("folder", folder.as_deref().unwrap_or_default()),
        ("where", place),
    ];
    let counts = [("count", pdfs.len())];
    match language {
        Some(language) => counted_in(language, "claim-pdfs-stay", &args, &counts),
        None => counted("claim-pdfs-stay", &args, &counts),
    }
}

pub(crate) fn batch(language: Language, batch: &crate::write::Batch) -> Vec<String> {
    let mut words = vec![count_in(language, "claim-intake", batch.added).unwrap_or_default()];
    if batch.without_pdf > 0 {
        words.push(count_in(language, "intake-pdf-not-saved", batch.without_pdf).unwrap_or_default());
    }
    words
}

pub(crate) fn stayed(count: usize) -> String {
    say(None, "claim-citations-stayed", &[("count", &count.to_string())])
}

pub(crate) fn collection(language: Language, report: &crate::write::zotero::CollectionReport) -> Vec<String> {
    let say = |id, args: &[(&str, &str)]| say(language, id, args);
    let title = match &report.receipt {
        Some(r) if r.version.is_none() => "claim-collection-unknown",
        Some(r) if r.added != r.expected => "claim-collection-partial",
        Some(_) => "claim-collection-saved",
        None if report.existing.is_some() => "collection-existing",
        None if report.confirm.is_none() => "collection-empty",
        None => "collection-review",
    };
    let mut lines = vec![say(title, &[("name", &report.name), ("library", &report.library)])];
    if let Some(r) = &report.receipt {
        lines.push(say(
            "claim-collection-receipt",
            &[
                ("key", &r.key),
                ("added", &r.added.len().to_string()),
                ("total", &r.expected.len().to_string()),
            ],
        ));
    }
    lines
}

pub(crate) fn library_undo(
    language: Language,
    step: &crate::write::undo::Step,
    pdfs: &[String],
    claims: &[Claim],
) -> String {
    use crate::write::undo::Step;
    let done = Claim::all_back(claims);
    let summary = match step {
        Step::Named { action, title, .. } if done && action == "attach-pdf" => {
            Some(say(language, "claim-detached", &[("file", title)]))
        }
        Step::Named { action, .. } if done && matches!(action.as_str(), "add-reference" | "import") => {
            Some(say(language, "claim-addition-back", &[]))
        }
        Step::Zotero { .. } if done => Some(say(language, "claim-addition-back", &[])),
        _ => None,
    };
    let detail = left(Some(language), pdfs, if summary.is_some() { &[] } else { claims });
    summary.into_iter().chain(detail).collect::<Vec<_>>().join(" ")
}

pub(crate) fn addition(language: Option<Language>, added: &crate::online::Added) -> Option<String> {
    use crate::online::Added;
    let (key, library, pdf) = match added {
        Added::Bibtex {
            key, attachment_saved, ..
        } => (key.as_str(), "BibTeX", attachment_saved),
        Added::Zotero {
            item,
            record,
            attachment_saved,
            ..
        } => {
            let title = record.as_ref().and_then(|record| record.csl.get("title")?.as_str());
            (title.unwrap_or(&item.key), "Zotero", attachment_saved)
        }
        Added::Preview { .. } | Added::Existing { .. } => return None,
    };
    let args = [
        ("spots", key),
        ("library", library),
        (
            "pdf",
            match pdf {
                Some(true) => "saved",
                Some(false) => "missing",
                None => "none",
            },
        ),
    ];
    match language {
        Some(language) => said(language, "claim-addition", &args),
        None => text("claim-addition", None, &args),
    }
}

/// Evidence kept until a window can report it in the person's language.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) enum Notice {
    File {
        file: String,
        undo: bool,
        claims: Vec<Claim>,
    },
    List {
        file: String,
        parts: Vec<Notice>,
    },
    Copies {
        file: String,
        entries: Became,
        present: Vec<String>,
        missing: Vec<String>,
    },
    OtherSave {
        file: String,
        kept: String,
    },
    Names {
        file: String,
        files: Vec<String>,
    },
    Lost,
    Damaged(String),
}

impl Notice {
    pub(crate) fn words(&self, language: Language) -> String {
        let line = |id, args: &[(&str, &str)]| say(language, id, args);
        match self {
            Self::File { file, undo, claims } => {
                let what = left(Some(language), &[], claims).unwrap_or_default();
                line(
                    if *undo { "claim-undo-in" } else { "claim-in" },
                    &[("file", file), ("what", &what)],
                )
            }
            Self::List { file, parts } => {
                let mut words = parts.iter().map(|p| p.words(language)).collect::<Vec<_>>();
                words.push(line(
                    if parts.is_empty() {
                        "claim-merge-interrupted"
                    } else {
                        "claim-check-citations"
                    },
                    &[("file", file)],
                ));
                words.join(" ")
            }
            Self::Copies {
                file,
                entries,
                present,
                missing,
            } => {
                let mut words = vec![line(
                    match entries {
                        Became::Done => "claim-attachments-written",
                        Became::NotDone => "claim-attachments-unwritten",
                        _ => "claim-attachments-interrupted",
                    },
                    &[("file", file)],
                )];
                for (id, names) in [
                    ("claim-attachments-present", present),
                    ("claim-attachments-missing", missing),
                ] {
                    if !names.is_empty() {
                        words.push(line(id, &[("files", &names.join(", "))]));
                    }
                }
                words.join(" ")
            }
            Self::OtherSave { file, kept } => line("claim-other-save", &[("file", file), ("kept", kept)]),
            Self::Names { file, files } => line(
                if files.is_empty() {
                    "claim-names-checked"
                } else {
                    "claim-rename-interrupted"
                },
                &[("file", file), ("files", &files.join(", "))],
            ),
            Self::Lost => line("claim-no-logbook", &[]),
            Self::Damaged(file) => line("claim-damaged", &[("file", file)]),
        }
    }
}

/// What became of a change, spot by spot, and the PDFs it leaves. The one place
/// that puts this in words.
pub fn left(language: Option<Language>, pdfs: &[String], claims: &[Claim]) -> Option<String> {
    let mut groups: BTreeMap<(Became, Option<&str>, bool), Vec<String>> = BTreeMap::new();
    for claim in claims {
        let spot = match (claim.spot.as_str(), language) {
            ("", Some(language)) => say(language, "claim-whole-file", &[]),
            ("", None) => counted("claim-whole-file", &[], &[]).unwrap_or_default(),
            (spot, _) => spot.to_owned(),
        };
        groups
            .entry((claim.is, claim.by.as_deref(), claim.folder_asked))
            .or_default()
            .push(spot);
    }
    let claims = groups.into_iter().flat_map(|((is, by, folder_asked), spots)| {
        let id = match is {
            Became::Done => "claim-done",
            Became::NotDone => "claim-not-done",
            Became::TakenBack => "claim-taken-back",
            Became::Changed => "claim-changed",
            Became::Used => "claim-used",
            Became::CantTell if by.is_some() => "claim-cant-tell-in",
            Became::CantTell => "claim-cant-tell",
            Became::Gone => "claim-gone",
            Became::Unknown => "claim-unknown",
        };
        let args = [("spots", &*spots.join(", ")), ("by", by.unwrap_or_default())];
        let counts = [("count", spots.len())];
        let say = |id| match language {
            Some(language) => counted_in(language, id, &args, &counts),
            None => counted(id, &args, &counts),
        };
        [say(id), folder_asked.then(|| say("claim-folder-asked")).flatten()]
    });
    let said: Vec<_> = claims.flatten().chain(pdfs_stay(language, pdfs)).collect();
    (!said.is_empty()).then(|| said.join(" "))
}

pub(crate) fn counted_in(
    language: Language,
    id: &str,
    args: &[(&str, &str)],
    counts: &[(&str, usize)],
) -> Option<String> {
    counted_with_marks(language, id, args, counts, Marks::Isolated)
}

fn counted_with_marks(
    language: Language,
    id: &str,
    args: &[(&str, &str)],
    counts: &[(&str, usize)],
    marks: Marks,
) -> Option<String> {
    let mut values = FluentArgs::new();
    for (name, value) in args {
        values.set(*name, FluentValue::from(*value));
    }
    for (name, count) in counts {
        values.set(*name, *count);
    }
    format_in(language, id, None, &values, marks)
}

/// A count is numeric so Fluent applies the language's plural categories.
pub(crate) fn count_in(language: Language, id: &str, count: usize) -> Option<String> {
    count_with(language, id, count, &[])
}

pub(crate) fn count_with(language: Language, id: &str, count: usize, args: &[(&str, &str)]) -> Option<String> {
    let mut values = FluentArgs::new();
    values.set("count", count);
    for (name, value) in args {
        values.set(*name, *value);
    }
    format_in(language, id, None, &values, Marks::Isolated)
}

fn format_in(
    language: Language,
    id: &str,
    attribute: Option<&str>,
    values: &FluentArgs<'_>,
    marks: Marks,
) -> Option<String> {
    let bundle = bundle_for(language, id, attribute);
    let message = bundle.get_message(id)?;
    let pattern = match attribute {
        Some(name) => message.get_attribute(name)?.value(),
        None => message.value()?,
    };
    let mut errors = Vec::new();
    let text = match marks {
        Marks::Plain => bundle.format_pattern(pattern, Some(values), &mut errors),
        Marks::Isolated => {
            let mut selectors = std::collections::BTreeSet::new();
            selected(bundle, pattern, &mut selectors, 0);
            let isolated: FluentArgs<'_> = values
                .iter()
                .map(|(name, value)| match value {
                    FluentValue::String(text) if !selectors.contains(name) && text.chars().any(char::is_alphabetic) => {
                        (name, FluentValue::from(format!("{}{text}{}", ISOLATE.0, ISOLATE.1)))
                    }
                    other => (name, other.clone()),
                })
                .collect();
            bundle.format_pattern(pattern, Some(&isolated), &mut errors)
        }
    };
    let text = text.into_owned();
    Some(match marks {
        Marks::Plain => text,
        Marks::Isolated => opened(language, text),
    })
}

/// The variables a pattern selects on, in it or in a message it refers to,
/// which see the same arguments. Terms get their own, so are not followed.
fn selected<'b>(
    bundle: &'b FluentBundle<FluentResource>,
    pattern: &'b fluent_syntax::ast::Pattern<&'b str>,
    found: &mut std::collections::BTreeSet<&'b str>,
    depth: usize,
) {
    use fluent_syntax::ast::{Expression, InlineExpression, PatternElement};
    fn inline<'b>(
        bundle: &'b FluentBundle<FluentResource>,
        expression: &'b InlineExpression<&'b str>,
        found: &mut std::collections::BTreeSet<&'b str>,
        depth: usize,
    ) {
        match expression {
            InlineExpression::MessageReference { id, attribute } => {
                let referred = bundle.get_message(id.name).and_then(|message| match attribute {
                    Some(name) => message.get_attribute(name.name).map(|attribute| attribute.value()),
                    None => message.value(),
                });
                if let Some(referred) = referred {
                    selected(bundle, referred, found, depth + 1);
                }
            }
            InlineExpression::Placeable { expression } => placeable(bundle, expression, found, depth),
            _ => {}
        }
    }
    fn placeable<'b>(
        bundle: &'b FluentBundle<FluentResource>,
        expression: &'b Expression<&'b str>,
        found: &mut std::collections::BTreeSet<&'b str>,
        depth: usize,
    ) {
        match expression {
            Expression::Inline(expression) => inline(bundle, expression, found, depth),
            Expression::Select { selector, variants } => {
                let mut chosen = selector;
                while let InlineExpression::FunctionReference { arguments, .. } = chosen {
                    let Some(first) = arguments.positional.first() else {
                        break;
                    };
                    chosen = first;
                }
                if let InlineExpression::VariableReference { id } = chosen {
                    found.insert(id.name);
                }
                inline(bundle, selector, found, depth);
                for variant in variants {
                    selected(bundle, &variant.value, found, depth);
                }
            }
        }
    }
    // A cycle is a broken catalogue; the catalogue tests refuse one.
    if depth > 8 {
        return;
    }
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            placeable(bundle, expression, found, depth);
        }
    }
}

/// The sentence for a code, then what this audience can do about it, if anything.
pub fn sentence(group: &str, code: impl Serialize, audience: Audience, args: &[(&str, &str)]) -> String {
    let id = id(group, code);
    render(&id, audience, None, args)
}

/// The same diagnostic with the reference named where the client knows it.
pub fn citation(error: ibis_core::contract::CitationError, audience: Audience, args: &[(&str, &str)]) -> String {
    let problem = error.problem();
    let mut arguments = args.to_vec();
    arguments.extend(
        problem
            .info
            .message
            .args
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    render(error.message_id(), audience, None, &arguments)
}

/// A message by its id, then what this audience can do about it.
pub fn render(
    id: &str,
    audience: Audience,
    context: Option<ibis_core::contract::CitationSurface>,
    args: &[(&str, &str)],
) -> String {
    render_in(language(), id, audience, context, args)
}

pub(crate) fn render_in(
    language: Language,
    id: &str,
    audience: Audience,
    context: Option<ibis_core::contract::CitationSurface>,
    args: &[(&str, &str)],
) -> String {
    let marks = if audience == Audience::App {
        Marks::Isolated
    } else {
        Marks::Plain
    };
    let text = |id, attribute, args| marked_in(language, id, attribute, args, marks);
    if audience == Audience::Cli && context.is_none() {
        let detail = if args.iter().any(|(key, value)| *key == "form" && *value != "normal") {
            text(id, Some("cli-form"), args)
        } else if args.iter().any(|(key, value)| *key == "options" && !value.is_empty()) {
            text(id, Some("cli-options"), args)
        } else {
            None
        };
        if let Some(detail) = detail {
            return detail;
        }
    }
    let named = args.iter().any(|(key, _)| *key == "reference");
    let app_detail = (audience == Audience::App && named && args.iter().any(|(key, _)| *key == "form"))
        .then(|| text(id, Some("app-named"), args))
        .flatten();
    let said = app_detail
        .or_else(|| named.then(|| text(id, Some("named"), args)).flatten())
        .or_else(|| text(id, None, args))
        .unwrap_or_else(|| id.into());
    let attribute = match context {
        Some(ibis_core::contract::CitationSurface::Bibliography) => "bibliography",
        None => audience.attribute(),
    };
    match text(id, Some(attribute), args) {
        Some(fix) => format!("{said} {fix}"),
        None => said,
    }
}

/// Why a library skipped a record or asks for a field to be checked, naming
/// the field when the source gave one. `None` when the warning gives no cause.
pub fn cause(warning: &ibis_sources::SourceWarning) -> Option<String> {
    let id = id("cause", warning.cause?);
    warning
        .field
        .as_deref()
        .and_then(|field| text(&id, Some("field"), &[("field", field)]))
        .or_else(|| text(&id, None, &[]))
}

/// An engine error in words: its reason when it gives one, else its code.
pub fn error(error: &EngineError, audience: Audience) -> String {
    problem(&(*error).into(), audience)
}

/// Render the engine's declared message and arguments at the last boundary.
pub fn problem(problem: &ibis_core::contract::Problem, audience: Audience) -> String {
    message(&problem.info.message, audience)
}

/// A declared message in this audience's words, as the app's catalogue says it.
pub fn message(message: &ibis_core::contract::Message, audience: Audience) -> String {
    message_in(language(), message, audience)
}

pub(crate) fn message_in(language: Language, message: &ibis_core::contract::Message, audience: Audience) -> String {
    let args: Vec<_> = message
        .args
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let said = render_in(language, &message.id, audience, message.context, &args);
    // The one thing a refused save leaves behind, whatever refused it.
    match message.args.get("pdfs") {
        Some(pdfs) => format!("{said} {}", say(language, "claim-failed-pdfs-stay", &[("files", pdfs)])),
        None => said,
    }
}

/// The fallback words for a code alone.
pub fn code(code: ErrorCode, audience: Audience) -> String {
    sentence("error", code, audience, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdfs_of_several_folders_are_not_said_to_be_in_the_first() {
        let say = |pdfs: [&str; 2]| pdfs_stay(Some(Language::English), &pdfs.map(str::to_owned)).unwrap();
        assert!(say(["PDFs/a.pdf", "PDFs/b.pdf"]).contains("in the folder"));
        assert!(!say(["PDFs/a.pdf", "b.pdf"]).contains("in the folder"));
    }
    use ibis_core::contract::{CitationError, CitationForm, CitationWarningCode, ErrorReason, LossField, Notice};
    use schemars::JsonSchema;
    use std::collections::BTreeSet;

    #[test]
    fn counts_choose_their_plural_form() {
        let kept = |count| {
            let counts = [("kept", count), ("unread", 0), ("retry", 0)];
            counted("cli-folder-kept", &[("folder", "invented")], &counts).unwrap_or_default()
        };
        assert!(kept(1).contains("kept 1 PDF in"), "{}", kept(1));
        assert!(kept(2).contains("kept 2 PDFs in"), "{}", kept(2));
    }

    #[test]
    fn arabic_isolates_mixed_direction_titles_and_uses_each_whole_number_plural() {
        let language = Language::Arabic;
        assert_eq!(direction_in(language), ibis_core::contract::Direction::RightToLeft);
        let title = "خرائط Tide 42 海";
        assert_eq!(
            say(language, "word-pane-cite-again", &[("title", title)]),
            format!("ابحث عن \u{2068}{title}\u{2069}")
        );
        assert_eq!(
            text_in(language, "word-pane-cite-again", None, &[("title", title)]),
            Some(format!("ابحث عن {title}"))
        );

        for (count, opening) in [
            (0, "لم يُنسخ أي عمل"),
            (1, "نُسخ عمل واحد"),
            (2, "نُسخ عملان"),
            (3, "نُسخت 3 أعمال"),
            (11, "نُسخ 11 عملًا"),
            (100, "نُسخ 100 عمل"),
        ] {
            assert_eq!(
                counted_in(
                    language,
                    "word-pane-copied",
                    &[("format", "CSL-JSON")],
                    &[("count", count)]
                ),
                Some(format!("{opening} بتنسيق \u{2068}CSL-JSON\u{2069}."))
            );
        }
    }

    /// The first letter sets a label's direction, and 90 Arabic messages start
    /// with a product's name.
    #[test]
    fn an_arabic_sentence_that_starts_with_a_latin_name_still_runs_right_to_left() {
        use unicode_bidi::{Direction, get_base_direction};
        let id = "reason-zotero-sharing-off";
        let plain = text_in(Language::Arabic, id, None, &[]).unwrap();
        assert_eq!(get_base_direction(plain.as_str()), Direction::Ltr);
        let shown = say(Language::Arabic, id, &[]);
        assert_eq!(get_base_direction(shown.as_str()), Direction::Rtl);
        assert_eq!(unmarked(&shown), plain);
        // A name alone, and every other language, stays as written.
        assert_eq!(opened(Language::Arabic, "Zotero".to_owned()), "Zotero");
        assert!(!say(Language::English, id, &[]).contains(RIGHT_TO_LEFT));
    }

    #[test]
    fn recovery_messages_resolve_without_source_text_or_missing_arguments() {
        let mut problems: Vec<ibis_core::contract::Problem> = ErrorCode::ALL
            .into_iter()
            .map(|code| EngineError::new(code).into())
            .collect();
        problems.extend(CitationError::ALL.into_iter().map(CitationError::problem));
        for name in names::<ErrorReason>() {
            let reason = serde_json::from_value(serde_json::json!(name)).unwrap_or_else(|error| panic!("{error}"));
            problems.push(EngineError::because(ErrorCode::BadInput, reason).into());
        }
        for name in names::<crate::write::WriteProblem>() {
            let refusal: crate::write::WriteProblem =
                serde_json::from_value(serde_json::json!(name)).unwrap_or_else(|error| panic!("{error}"));
            problems.push(refusal.problem());
        }
        problems.push(crate::write::WriteError::about("title").into());
        for problem in problems {
            let said = super::problem(&problem, Audience::App);
            assert!(
                !said.is_empty() && !said.contains("{$") && !said.contains("{ $"),
                "{problem:?}: {said}"
            );
            assert!(text(&problem.info.message.id, None, &[]).is_some(), "{problem:?}");
        }
    }

    /// Every value a code can take, from its own schema.
    fn names<T: JsonSchema>() -> Vec<String> {
        let schema = serde_json::to_value(schemars::schema_for!(T)).unwrap_or_default();
        let listed = schema["enum"]
            .as_array()
            .cloned()
            .or_else(|| {
                // A code with an unlisted `Unknown` lists its values in one `oneOf` entry.
                schema["oneOf"].as_array().map(|variants| {
                    variants
                        .iter()
                        .flat_map(|variant| match variant["enum"].as_array() {
                            Some(values) => values.clone(),
                            None => vec![variant["const"].clone()],
                        })
                        .collect()
                })
            })
            .unwrap_or_default();
        listed
            .iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect()
    }

    fn engine_ids() -> BTreeSet<String> {
        let mut ids = BTreeSet::new();
        for (group, names) in [
            ("error", names::<ErrorCode>()),
            ("reason", names::<ErrorReason>()),
            ("warning", names::<CitationWarningCode>()),
            ("source-warning", names::<ibis_sources::WarningCode>()),
            ("loss", names::<LossField>()),
            ("notice", names::<Notice>()),
            ("form", names::<CitationForm>()),
            ("cause", names::<ibis_sources::WarningCause>()),
        ] {
            assert!(!names.is_empty(), "{group} lists its codes");
            ids.extend(names.into_iter().map(|name| format!("{group}-{name}")));
        }
        ids.extend(
            CitationError::ALL
                .into_iter()
                .map(|error| error.message_id().to_owned()),
        );
        let refusals: Vec<crate::write::WriteProblem> = names::<crate::write::WriteProblem>()
            .into_iter()
            .filter_map(|name| serde_json::from_value(serde_json::Value::String(name)).ok())
            .collect();
        assert!(!refusals.is_empty(), "refusal lists its codes");
        for refusal in refusals {
            ids.insert(refusal.problem().info.message.id);
        }
        ids.insert(
            crate::write::WriteError::about("title")
                .problem()
                .info
                .message
                .id
                .clone(),
        );
        ids
    }

    /// Each message's id, from the lines that start one.
    fn catalogue_ids() -> Vec<String> {
        assert!(
            FluentResource::try_new(SOURCE.to_owned()).is_ok(),
            "the catalogue parses"
        );
        SOURCE
            .lines()
            .filter_map(|line| line.split_once(" =").map(|(id, _)| id))
            .filter(|id| id.chars().next().is_some_and(|first| first.is_ascii_lowercase()))
            .filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_worker_speaks_the_language_of_the_request_that_started_it() {
        let _speaking = speak(Language::ChineseSimplified);
        let carried = std::thread::spawn(carried(language)).join().unwrap();
        let plain = std::thread::spawn(language).join().unwrap();
        assert_eq!(carried, Language::ChineseSimplified);
        assert_eq!(plain, Language::English);
    }

    #[test]
    fn every_engine_code_has_words_and_no_engine_message_is_unused() {
        let catalogue = catalogue_ids();
        let unique: BTreeSet<_> = catalogue.iter().cloned().collect();
        assert_eq!(unique.len(), catalogue.len(), "a message id is repeated");
        let engine: BTreeSet<_> = unique
            .iter()
            .filter(|id| GROUPS.iter().any(|group| id.starts_with(&format!("{group}-"))))
            .cloned()
            .collect();
        assert_eq!(
            engine,
            engine_ids(),
            "the catalogue's engine messages and the engine's codes differ"
        );
        for id in &engine {
            assert!(
                text(id, None, &[]).is_some_and(|text| !text.is_empty()),
                "{id} has a sentence"
            );
        }
    }

    /// One name per thing: a surface or command keeps the name it shows,
    /// so a person who reads a name in a tip finds the same name on screen.
    /// Shared names are Fluent terms (`-commands-name`) or message references.
    #[test]
    fn every_thing_has_one_name_in_english() {
        let synonyms: [(&str, &str); 3] = [
            // The command list is Commands, from Cmd+K, Ctrl+K and `>`.
            (r"\b(open|in|from) Actions\b", "{ -commands-name }"),
            (r"\bActions menu\b", "{ -commands-name }"),
            // The command that checks copied citations.
            (r"\bVerify Citations\b", "{ verify-command }"),
        ];
        for line in SOURCE.lines().filter(|line| !line.starts_with('#')) {
            for (pattern, name) in synonyms {
                let pattern = regex::Regex::new(pattern).unwrap();
                assert!(!pattern.is_match(line), "say {name} instead: {line}");
            }
        }
    }

    #[test]
    fn every_translation_fits_english() {
        for (tag, translation) in translations_on_disk() {
            assert_eq!(
                parity::problems(SOURCE, &translation, &tag),
                Vec::<String>::new(),
                "{tag}"
            );
        }
    }

    /// Every translation in `locales/`, listed in the language list or still
    /// being drafted, by tag.
    fn translations_on_disk() -> Vec<(String, String)> {
        let folder = folders().remove(0);
        let mut found: Vec<(String, String)> = std::fs::read_dir(&folder)
            .unwrap()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let tag = path.file_name()?.to_str()?.strip_suffix(".ftl")?.to_owned();
                let read = |folder: std::path::PathBuf| std::fs::read_to_string(folder.join(format!("{tag}.ftl"))).ok();
                let words: Vec<_> = folders().into_iter().filter_map(read).collect();
                (tag != Language::English.tag()).then(|| (tag.clone(), words.join("\n")))
            })
            .collect();
        found.sort();
        found
    }

    /// Where words are kept: the catalogue first, then each ability's own.
    fn folders() -> Vec<std::path::PathBuf> {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let abilities = std::fs::read_dir(here.join("src/abilities")).unwrap();
        std::iter::once(here.join("../../locales"))
            .chain(
                abilities
                    .map(|entry| entry.unwrap().path().join("words"))
                    .filter(|path| path.is_dir()),
            )
            .collect()
    }

    fn read_record(tag: &str) -> record::Record {
        let folders = folders().into_iter();
        folders.flat_map(|folder| recorded_in(&folder, tag)).collect()
    }

    fn recorded_in(folder: &std::path::Path, tag: &str) -> record::Record {
        let text = std::fs::read_to_string(folder.join("from.json"));
        text.map(|text| record::read(&text, tag)).unwrap_or_default()
    }

    /// English speaks plainly, in contractions (couldn’t, can’t, isn’t), as
    /// Apple, Microsoft and GNOME write for their systems.
    #[test]
    fn english_is_written_with_contractions() {
        let full = regex::Regex::new(
            r"(?i)(?:^|[^\w-])(could not|cannot|is not|does not|did not|was not|are not|has not|have not|do not|were not|would not|should not|will not)(?:[^\w-]|$)",
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let found: Vec<&str> = SOURCE
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .filter(|line| full.is_match(line.split_once(" = ").map_or(*line, |(_, value)| value)))
            .map(str::trim)
            .collect();
        assert!(
            found.is_empty(),
            "Write these with contractions, such as couldn’t or isn’t: {found:#?}"
        );
    }

    /// Every message a translation has records the English it was made
    /// from, so a later change of English can be found.
    #[test]
    fn every_translation_records_the_english_it_follows() {
        for (tag, translation) in translations_on_disk() {
            let recorded: Vec<String> = read_record(&tag).into_keys().collect();
            assert_eq!(
                recorded,
                record::ids(&translation),
                "run node scripts/translations.mjs record {tag}"
            );
        }
    }

    /// A new message needs no draft: English says it. A draft of English that
    /// has changed since would say something else, so it is redone or taken out.
    /// While nobody can choose a draft, English changes alone: all are redone together.
    #[test]
    fn no_draft_says_what_english_no_longer_does() {
        if !ibis_core::contract::Resting::DraftLanguages.offered() {
            return;
        }
        let drafts = Language::ALL
            .into_iter()
            .filter(|language| language.review() == ibis_core::contract::Review::Machine);
        let old: Vec<_> = drafts
            .flat_map(|language| {
                let stale = record::stale(SOURCE, source(language), &read_record(language.tag()));
                stale.into_iter().map(move |id| format!("{} {id}", language.tag()))
            })
            .collect();
        assert!(
            old.is_empty(),
            "Redo these drafts and record them, or remove them and their records:\n{}",
            old.join("\n")
        );
    }

    /// `node scripts/translations.mjs` takes comma-separated language tags.
    /// `stale` lists messages whose English changed, in every language if no
    /// tags were given. `record` notes the English for the given ids or just
    /// the messages each language's record lacks.
    #[test]
    #[ignore = "run by node scripts/translations.mjs"]
    fn translations() -> Result<(), String> {
        let action = std::env::var("IBIS_TRANSLATIONS").unwrap_or_default();
        let mut languages = translations_on_disk();
        let every: Vec<String> = languages.iter().map(|(tag, _)| tag.clone()).collect();
        if let Ok(only) = std::env::var("IBIS_TRANSLATIONS_LANGUAGE") {
            let tags: Vec<_> = only.split(',').collect();
            for &tag in &tags {
                if tag.is_empty() {
                    return Err("Empty language tag".to_owned());
                }
                if !languages.iter().any(|(name, _)| name == tag) {
                    return Err(format!("Unknown language '{tag}'"));
                }
            }
            languages.retain(|(tag, _)| tags.contains(&tag.as_str()));
        } else if action == "record" {
            return Err("Give at least one language to record".to_owned());
        }
        let ids: Vec<String> = std::env::var("IBIS_TRANSLATIONS_IDS")
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        for (tag, translation) in languages {
            let record = read_record(&tag);
            match action.as_str() {
                "stale" => {
                    for id in record::stale(SOURCE, &translation, &record) {
                        println!("{tag} {id}");
                    }
                }
                "record" => {
                    let chosen = if ids.is_empty() {
                        record::ids(&translation)
                            .into_iter()
                            .filter(|id| !record.contains_key(id))
                            .collect()
                    } else {
                        ids.clone()
                    };
                    let updated = record::recorded(SOURCE, &translation, &record, &chosen);
                    for folder in folders() {
                        let mut records: std::collections::BTreeMap<_, _> = every
                            .iter()
                            .filter(|tag| folder.join(format!("{tag}.ftl")).is_file())
                            .map(|tag| (tag.clone(), recorded_in(&folder, tag)))
                            .collect();
                        let Some(own) = records.get_mut(&tag) else { continue };
                        let words = std::fs::read_to_string(folder.join(format!("{tag}.ftl"))).unwrap();
                        let ids = record::ids(&words).into_iter();
                        *own = ids
                            .filter_map(|id| updated.get_key_value(&id))
                            .map(|(id, english)| (id.clone(), english.clone()))
                            .collect();
                        std::fs::write(folder.join("from.json"), record::write(&records)).unwrap();
                    }
                    println!("{tag}: recorded {} messages", chosen.len());
                }
                other => panic!("unknown action {other:?}: stale or record"),
            }
        }
        Ok(())
    }

    #[test]
    fn a_pseudo_language_rewrites_the_words_but_not_what_fills_them() {
        let pseudo = pseudo_bundle(Pseudo::Accented);
        let english = bundle_in(Language::English);
        let say = |id: &str, attribute: Option<&str>, args: &[(&str, &str)]| {
            let chosen = choose(pseudo, english, id, attribute);
            let message = chosen.get_message(id)?;
            let pattern = match attribute {
                Some(name) => message.get_attribute(name)?.value(),
                None => message.value()?,
            };
            let mut values = FluentArgs::new();
            for (name, value) in args {
                values.set(*name, FluentValue::from(*value));
            }
            Some(
                chosen
                    .format_pattern(pattern, Some(&values), &mut Vec::new())
                    .into_owned(),
            )
        };
        assert_eq!(
            say("welcome-type", None, &[("value", "see")]).as_deref(),
            Some("Ţýþéé see"),
        );
        assert_eq!(
            say("reader-page-of", None, &[])
                .as_deref()
                .map(|text| text.starts_with("ÞĐƑ þààĝéé")),
            Some(true)
        );
        // Terminals and agents read English.
        assert_eq!(
            say("error-usage", Some("cli"), &[]).as_deref(),
            Some("See: ibis --help")
        );
        assert_eq!(
            say("error-usage", Some("agent"), &[])
                .as_deref()
                .map(|text| text.starts_with("The ")),
            Some(true)
        );
    }

    /// The interface isolates each argument with letters, so a title keeps
    /// its own direction; a selector, a number, a terminal and a file do not.
    #[test]
    fn interface_text_isolates_names_and_nothing_else() {
        let args = [("name", "Ibis"), ("platform", "windows")];
        // `$platform` chooses a variant in the message it refers to.
        assert_eq!(
            say(Language::English, "general-login-needs-approval", &args),
            "macOS is waiting for your approval. Turn on \u{2068}Ibis\u{2069} in Settings › Apps › Startup."
        );
        assert_eq!(
            text_in(Language::English, "general-login-needs-approval", None, &args).as_deref(),
            Some("macOS is waiting for your approval. Turn on Ibis in Settings › Apps › Startup.")
        );
        assert_eq!(
            count_in(Language::English, "picker-result-count", 3)
                .as_deref()
                .map(|text| text.contains('\u{2068}')),
            Some(false)
        );
        assert_eq!(
            unmarked(&say(Language::English, "general-login-needs-approval", &args)),
            text_in(Language::English, "general-login-needs-approval", None, &args).unwrap()
        );
    }

    #[test]
    fn a_missing_message_falls_back_whole_to_english_with_english_plurals() {
        let bundle = |tag: &str, source: &str| {
            let mut bundle = FluentBundle::new_concurrent(vec![tag.parse().unwrap_or_default()]);
            bundle.set_use_isolating(false);
            let _ = bundle
                .add_resource(FluentResource::try_new(source.to_owned()).unwrap_or_else(|(resource, _)| resource));
            bundle
        };
        let english = bundle(
            "en-US",
            "kept = { $count ->\n    [one] Kept one.\n   *[other] Kept { $count }.\n}\nopen = Open\n    .app = Choose one.\n    .cli = See: ibis --help\nbroken = Fine\n",
        );
        let russian = bundle("ru", "open = Открыть\n    .app = Выберите.\nbroken = { $\n");
        let say = |id: &str, attribute: Option<&str>, count: usize| {
            let chosen = choose(&russian, &english, id, attribute);
            let message = chosen.get_message(id)?;
            let pattern = match attribute {
                Some(name) => message.get_attribute(name)?.value(),
                None => message.value()?,
            };
            let mut values = FluentArgs::new();
            values.set("count", count);
            Some(
                chosen
                    .format_pattern(pattern, Some(&values), &mut Vec::new())
                    .into_owned(),
            )
        };
        assert_eq!(say("open", None, 0).as_deref(), Some("Открыть"));
        assert_eq!(say("open", Some("app"), 0).as_deref(), Some("Выберите."));
        assert_eq!(say("open", Some("cli"), 0).as_deref(), Some("See: ibis --help"));
        // English words, English plurals: 21 is "other" in English, "one" in Russian.
        assert_eq!(say("kept", None, 21).as_deref(), Some("Kept 21."));
        assert_eq!(say("kept", None, 1).as_deref(), Some("Kept one."));
        assert_eq!(
            say("broken", None, 0).as_deref(),
            Some("Fine"),
            "a message that does not parse is English's"
        );
    }

    #[test]
    fn every_language_is_listed_once_with_its_catalogue() {
        let tags: BTreeSet<_> = Language::ALL.iter().map(|language| language.tag()).collect();
        assert_eq!(tags.len(), Language::ALL.len(), "a tag is repeated");
        assert_eq!(Language::ALL[0], Language::English, "English comes first");
        let files: BTreeSet<_> = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../locales"))
            .unwrap_or_else(|error| panic!("{error}"))
            .filter_map(|entry| {
                let name = entry.ok()?.file_name().into_string().ok()?;
                name.strip_suffix(".ftl").map(str::to_owned)
            })
            .collect();
        // A catalogue not yet in the list is a draft: the build leaves it out
        // until it covers what people see, and the tests still check it.
        let listed: BTreeSet<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
        assert!(listed.is_subset(&files), "a listed language has no locales/*.ftl");
        for language in Language::ALL {
            assert_eq!(Language::from_tag(language.tag()), Some(language));
            assert!(!language.name().is_empty());
            let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../locales");
            let file = std::fs::read_to_string(format!("{file}/{}.ftl", language.tag()));
            // The abilities' own words follow it.
            let whole = file.is_ok_and(|file| source(language).starts_with(&file));
            assert!(whole, "{} is bundled", language.tag());
        }
        for (option, language) in ibis_core::contract::settings::InterfaceLanguage::OPTIONS[1..]
            .iter()
            .zip(Language::ALL)
        {
            assert_eq!(
                say(Language::English, option.label, &[]),
                language.name(),
                "{} is named in its own language",
                language.tag()
            );
        }
    }
}
