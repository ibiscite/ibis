//! The Ibis Demo: a window to show Ibis to others, teach it and explore it
//! safely. It runs the real picker over the bundled sample references in a
//! settings profile of its own, and pastes into a pretend document whose tabs
//! stand for a LaTeX editor, a Markdown editor and a word processor, beside a
//! static example of an AI app using Ibis's MCP tools.
//!
//! The engine owns everything a shell shows or seeds: the words, the tabs and
//! the format each one takes, the tour, the example conversation and the
//! profile. Shells draw it and report the tour's events; they keep nothing of
//! their own, so Windows and Linux reuse it unchanged.

use crate::keys;
use crate::settings::{self, LibrarySetting, Settings};
use ibis_core::citable::CitableFields;
use ibis_core::contract::LibraryObject;
use ibis_core::contract::picker::PickerActionId;
use ibis_core::contract::settings::WritingPlace;
use ibis_core::destination::{AppId, System};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

/// Famous papers, public bibliographic metadata only (GUIDE.md).
pub const SAMPLES: &str = include_str!("../resources/samples.csljson");

/// The sample library's file in a demo profile; its stem is the name the picker shows.
pub const LIBRARY_FILE: &str = "Sample References.json";
const LIBRARY_COPY: &str = "Demo Library Copy.json";
const CHECK_DRAFT: &str = "Demo Draft.md";
const READING_LIST: &str = "Demo Reading List.md";

/// Everything the Demo window shows, in the shell's language.
#[derive(Serialize, JsonSchema)]
pub struct Demo {
    /// The window's title, and the Help menu item that opens it.
    pub title: &'static str,
    /// Under the title: what the demo is and that it changes nothing of yours.
    pub line: &'static str,
    /// The window's subtitle: the library the demo cites from.
    pub library: &'static str,
    /// Summons the picker over the document, for those without the shortcut yet.
    pub cite: &'static str,
    pub end: &'static str,
    pub present: &'static str,
    pub end_presentation: &'static str,
    pub presenter_notes: &'static str,
    pub replay_scene: &'static str,
    /// The scene menu in the toolbar.
    pub scene: &'static str,
    /// Present mode opens and closes on a slide of its own: what Ibis is,
    /// then where to get it.
    pub intro_title: &'static str,
    pub intro_line: &'static str,
    pub outro_title: &'static str,
    pub outro_line: &'static str,
    pub previous_scene: &'static str,
    pub next_scene: &'static str,
    pub library_copy: &'static str,
    pub choose_library_copy: &'static str,
    pub library_import_failed: &'static str,
    pub word_unavailable: &'static str,
    pub markdown_unavailable: &'static str,
    pub latex_unavailable: &'static str,
    pub external_failed: &'static str,
    pub tabs: Vec<DemoTab>,
    /// Present mode's drawn slides, for what a live scene cannot show.
    pub explainers: Vec<DemoExplainer>,
    /// Present mode, stop by stop, as the arrow keys move through it.
    pub talk: Vec<DemoTalkStop>,
    pub tour_title: &'static str,
    /// "{IBIS_VALUE} of {IBIS_COUNT} done".
    pub tour_progress: &'static str,
    pub tour_done: &'static str,
    pub reset: &'static str,
    pub reset_line: &'static str,
    pub steps: Vec<DemoStep>,
    /// The AI tab: a label that says the conversation is an invented example.
    pub example: &'static str,
    pub example_line: &'static str,
    pub example_continue: &'static str,
    pub conversation: Vec<DemoTurn>,
}

/// One tab of the pretend document.
#[derive(Serialize, JsonSchema)]
pub struct DemoTab {
    pub id: DemoTabId,
    /// The tab's name: a file name, or a document title.
    pub title: &'static str,
    /// A prompt for the presenter.
    pub cue: &'static str,
    /// In Present mode the scene opens on a slide: the feature in a few
    /// words, then one line on what the audience is about to see.
    pub slide_title: &'static str,
    pub slide_line: &'static str,
    pub manuscript: Option<&'static str>,
    pub action: Option<&'static str>,
    /// The text the tab starts with; the citation goes in where the cursor is.
    pub text: Option<&'static str>,
    /// The app the picker treats the tab as: a listed app of its kind, so
    /// Enter pastes as it would there. The demo profile remembers the tab's
    /// format for it, and the picker names it by the tab's title.
    pub app: Option<&'static str>,
    /// The format the demo profile remembers for the tab, an output id.
    pub format: Option<String>,
    /// The tab's place to write, shared with Welcome, for its mark.
    pub place: Option<WritingPlace>,
}

/// One stop of the talk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DemoTalkStop {
    Intro,
    /// A drawn slide, by its place among the explainers.
    Explainer {
        index: usize,
    },
    /// A tab shown live, under its heading.
    Scene {
        tab: DemoTabId,
    },
    Outro,
}

/// A drawn slide: a title, one line, then a few boxes joined by arrows.
#[derive(Serialize, JsonSchema)]
pub struct DemoExplainer {
    pub title: &'static str,
    pub line: &'static str,
    /// Arrows between the boxes, for a flow; none for a list.
    pub joined: bool,
    pub steps: Vec<DemoExplainerStep>,
}

#[derive(Serialize, JsonSchema)]
pub struct DemoExplainerStep {
    pub kind: DemoExplainerKind,
    pub title: &'static str,
    pub line: &'static str,
}

/// What a box stands for; each shell draws its own mark for it.
#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DemoExplainerKind {
    Library,
    Ibis,
    Editors,
    AiApp,
    Offline,
    Online,
    Shortcut,
    Pane,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DemoTabId {
    Latex,
    Markdown,
    Word,
    Check,
    Share,
    Ai,
}

/// One tour step. Its id is the event that completes it: shells report the
/// event when the picker does that thing, and the step ticks.
#[derive(Serialize, JsonSchema)]
pub struct DemoStep {
    pub id: DemoEvent,
    pub title: &'static str,
    pub hint: &'static str,
    /// The step's primary key on this system; none means the person's
    /// shortcut for opening Ibis.
    pub keys: Option<ibis_core::contract::picker::PickerKeyChord>,
}

/// What the picker did in the demo, as shells report it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DemoEvent {
    /// A citation reached the document.
    Cite,
    /// A citation of two or more references reached the document.
    Add,
    /// A citation with a page or other locator reached the document.
    Locator,
    /// The format changed while the picker was open.
    Format,
    /// Peek opened.
    Peek,
    /// A bibliography entry reached the document.
    Bibliography,
    /// Commands opened.
    Commands,
}

/// One turn of the example conversation.
#[derive(Serialize, JsonSchema)]
pub struct DemoTurn {
    pub role: DemoRole,
    /// For a tool turn, the MCP tool's name as `ibis mcp` lists it.
    pub tool: Option<&'static str>,
    pub text: &'static str,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DemoRole {
    Person,
    Tool,
    Assistant,
}

/// The demo on `system`.
pub fn demo(system: System) -> Demo {
    // Desktop Word has no Linux version: there the talk shows LibreOffice.
    let writer = matches!(system, System::Linux);
    let tab = |id, title, cue, text, place: Option<WritingPlace>| DemoTab {
        id,
        title,
        cue,
        slide_title: match id {
            DemoTabId::Latex => "demo-slide-latex",
            DemoTabId::Markdown => "demo-slide-markdown",
            DemoTabId::Word if writer => "demo-slide-writer",
            DemoTabId::Word => "demo-slide-word",
            DemoTabId::Check => "demo-slide-check",
            DemoTabId::Share => "demo-slide-share",
            DemoTabId::Ai => "demo-slide-ai",
        },
        slide_line: match id {
            DemoTabId::Latex => "demo-slide-latex-line",
            DemoTabId::Markdown => "demo-slide-markdown-line",
            DemoTabId::Word if writer => "demo-slide-writer-line",
            DemoTabId::Word => "demo-slide-word-line",
            DemoTabId::Check => "demo-slide-check-line",
            DemoTabId::Share => "demo-slide-share-line",
            DemoTabId::Ai => "demo-slide-ai-line",
        },
        manuscript: match id {
            DemoTabId::Check => Some(CHECK_DRAFT),
            DemoTabId::Share => Some(READING_LIST),
            _ => None,
        },
        action: match id {
            DemoTabId::Latex => Some("demo-compile-latex"),
            DemoTabId::Markdown => Some("demo-render-markdown"),
            // Only the Mac's Demo hands its essay to Word itself.
            DemoTabId::Word if matches!(system, System::Macos) => Some("demo-open-word"),
            DemoTabId::Check => Some("demo-check-action"),
            DemoTabId::Share => Some("demo-share-action"),
            _ => None,
        },
        text,
        app: stand_in(id, system),
        format: place.map(|place| tab_format(place).to_owned()),
        place,
    };
    let step = |id, title, hint, action: Option<PickerActionId>| DemoStep {
        id,
        title,
        hint,
        keys: action.and_then(|action| keys::default_chords(action, system).into_iter().next()),
    };
    let turn = |role, tool, text| DemoTurn { role, tool, text };
    let explain = |kind, title: &'static str| DemoExplainerStep {
        kind,
        title,
        line: match title {
            "demo-explain-library" => "demo-explain-library-line",
            "demo-explain-ibis" => "demo-explain-ibis-line",
            "demo-explain-editors" => "demo-explain-editors-line",
            "demo-explain-ai-app" => "demo-explain-ai-app-line",
            "demo-explain-ibis-tools" => "demo-explain-ibis-tools-line",
            "demo-explain-word-shortcut" => "demo-explain-word-shortcut-line",
            "demo-explain-word-pane" => "demo-explain-word-pane-line",
            "demo-explain-writer-shortcut" => "demo-explain-writer-shortcut-line",
            "demo-explain-writer-menu" => "demo-explain-writer-menu-line",
            "demo-explain-fit-library" => "demo-explain-fit-library-line",
            "demo-explain-fit-offline" => "demo-explain-fit-offline-line",
            "demo-explain-fit-online" => "demo-explain-fit-online-line",
            _ => "demo-explain-library-local-line",
        },
    };
    Demo {
        title: "demo-title",
        line: "demo-line",
        library: "setup-sample-title",
        cite: "demo-cite",
        end: "demo-end",
        present: "demo-present",
        end_presentation: "demo-end-presentation",
        presenter_notes: "demo-presenter-notes",
        replay_scene: "demo-replay-scene",
        scene: "demo-scene",
        intro_title: "demo-intro-title",
        intro_line: "demo-intro-line",
        outro_title: "demo-outro-title",
        outro_line: "demo-outro-line",
        previous_scene: "demo-previous-scene",
        next_scene: "demo-next-scene",
        library_copy: "demo-library-copy",
        choose_library_copy: "demo-choose-library-copy",
        library_import_failed: "demo-library-import-failed",
        word_unavailable: "demo-word-unavailable",
        markdown_unavailable: "demo-markdown-unavailable",
        latex_unavailable: "demo-latex-unavailable",
        external_failed: "demo-external-failed",
        tabs: vec![
            tab(
                DemoTabId::Latex,
                "demo-tab-latex",
                "demo-cue-latex",
                Some("demo-text-latex"),
                Some(WritingPlace::Latex),
            ),
            tab(
                DemoTabId::Markdown,
                "demo-tab-markdown",
                "demo-cue-markdown",
                Some("demo-text-markdown"),
                Some(WritingPlace::Markdown),
            ),
            tab(
                DemoTabId::Word,
                "demo-tab-word",
                if matches!(system, System::Macos) {
                    "demo-cue-word"
                } else {
                    "demo-cue-essay"
                },
                Some("demo-text-word"),
                Some(WritingPlace::Word),
            ),
            tab(DemoTabId::Check, "demo-tab-check", "demo-cue-check", None, None),
            tab(DemoTabId::Share, "demo-tab-share", "demo-cue-share", None, None),
            tab(DemoTabId::Ai, "demo-tab-ai", "demo-cue-ai", None, None),
        ],
        // First a sentence finished live, then how it worked, the same reference
        // elsewhere and a check. The scenes after the closing slide are for questions.
        talk: vec![
            DemoTalkStop::Intro,
            DemoTalkStop::Scene {
                tab: DemoTabId::Markdown,
            },
            DemoTalkStop::Explainer { index: 0 },
            DemoTalkStop::Scene { tab: DemoTabId::Latex },
            DemoTalkStop::Explainer { index: 1 },
            DemoTalkStop::Scene { tab: DemoTabId::Word },
            DemoTalkStop::Scene { tab: DemoTabId::Check },
            DemoTalkStop::Explainer { index: 2 },
            DemoTalkStop::Outro,
            DemoTalkStop::Scene { tab: DemoTabId::Share },
            DemoTalkStop::Explainer { index: 3 },
            DemoTalkStop::Scene { tab: DemoTabId::Ai },
        ],
        explainers: vec![
            DemoExplainer {
                title: "demo-explain-how",
                line: "demo-explain-how-line",
                joined: true,
                steps: vec![
                    explain(DemoExplainerKind::Library, "demo-explain-library"),
                    explain(DemoExplainerKind::Ibis, "demo-explain-ibis"),
                    explain(DemoExplainerKind::Editors, "demo-explain-editors"),
                ],
            },
            if writer {
                DemoExplainer {
                    title: "demo-explain-writer",
                    line: "demo-explain-writer-line",
                    joined: false,
                    steps: vec![
                        explain(DemoExplainerKind::Shortcut, "demo-explain-writer-shortcut"),
                        explain(DemoExplainerKind::Pane, "demo-explain-writer-menu"),
                    ],
                }
            } else {
                DemoExplainer {
                    title: "demo-explain-word",
                    line: "demo-explain-word-line",
                    joined: false,
                    steps: vec![
                        explain(DemoExplainerKind::Shortcut, "demo-explain-word-shortcut"),
                        explain(DemoExplainerKind::Pane, "demo-explain-word-pane"),
                    ],
                }
            },
            DemoExplainer {
                title: "demo-explain-fit",
                line: "demo-explain-fit-line",
                joined: false,
                steps: vec![
                    explain(DemoExplainerKind::Library, "demo-explain-fit-library"),
                    explain(DemoExplainerKind::Offline, "demo-explain-fit-offline"),
                    explain(DemoExplainerKind::Online, "demo-explain-fit-online"),
                ],
            },
            DemoExplainer {
                title: "demo-explain-ai",
                line: "demo-explain-ai-line",
                joined: true,
                steps: vec![
                    explain(DemoExplainerKind::AiApp, "demo-explain-ai-app"),
                    explain(DemoExplainerKind::Ibis, "demo-explain-ibis-tools"),
                    explain(DemoExplainerKind::Library, "demo-explain-library-local"),
                ],
            },
        ],
        tour_title: "demo-tour-title",
        tour_progress: "demo-tour-progress",
        tour_done: "demo-tour-done",
        reset: "demo-reset",
        reset_line: "demo-reset-line",
        steps: vec![
            step(DemoEvent::Cite, "demo-step-cite", "demo-step-cite-hint", None),
            step(
                DemoEvent::Add,
                "demo-step-add",
                "demo-step-add-hint",
                Some(PickerActionId::Toggle),
            ),
            step(
                DemoEvent::Locator,
                "demo-step-locator",
                "demo-step-locator-hint",
                Some(PickerActionId::Page),
            ),
            step(
                DemoEvent::Format,
                "demo-step-format",
                "demo-step-format-hint",
                Some(PickerActionId::Format),
            ),
            step(
                DemoEvent::Peek,
                "demo-step-peek",
                "demo-step-peek-hint",
                Some(PickerActionId::Peek),
            ),
            step(
                DemoEvent::Bibliography,
                "demo-step-bibliography",
                "demo-step-bibliography-hint",
                Some(PickerActionId::Actions),
            ),
            step(
                DemoEvent::Commands,
                "demo-step-commands",
                "demo-step-commands-hint",
                Some(PickerActionId::Actions),
            ),
        ],
        example: "demo-example",
        example_line: "demo-example-line",
        example_continue: "demo-example-continue",
        conversation: vec![
            turn(DemoRole::Person, None, "demo-ai-ask"),
            turn(DemoRole::Tool, Some("search"), "demo-ai-search"),
            turn(DemoRole::Tool, Some("cite"), "demo-ai-cite"),
            turn(DemoRole::Assistant, None, "demo-ai-answer"),
            turn(DemoRole::Person, None, "demo-ai-check"),
            turn(DemoRole::Tool, Some("verify"), "demo-ai-verify"),
            turn(DemoRole::Assistant, None, "demo-ai-verified"),
        ],
    }
}

/// The listed app each document tab stands in for on `system`: plain
/// editors that paste with ⌘V, never Word (its live fields go through the
/// Office add-in) or an app with citation plugins. Linux pastes into no
/// app, so there the tabs are pretend apps that only the demo profile knows.
fn stand_in(tab: DemoTabId, system: System) -> Option<&'static str> {
    match (system, tab) {
        (_, DemoTabId::Check | DemoTabId::Share | DemoTabId::Ai) => None,
        (System::Macos, DemoTabId::Latex) => Some("texshop"),
        (System::Macos, DemoTabId::Markdown) => Some("abnerworks.typora"),
        (System::Macos, DemoTabId::Word) => Some("com.apple.textedit"),
        (System::Windows, DemoTabId::Latex) => Some("texstudio.exe"),
        (System::Windows, DemoTabId::Markdown) => Some("typora.exe"),
        (System::Windows, DemoTabId::Word) => Some("notepad.exe"),
        (_, DemoTabId::Latex) => Some("org.ibiscite.demo.latex"),
        (_, DemoTabId::Markdown) => Some("org.ibiscite.demo.markdown"),
        (_, DemoTabId::Word) => Some("org.ibiscite.demo.word"),
    }
}

/// The format a place to write takes, as Welcome's choice of it would set.
fn tab_format(place: WritingPlace) -> &'static str {
    crate::settings::declaration::key_format(place).unwrap_or(crate::outputs::DEFAULT_STYLE)
}

impl Demo {
    /// Every catalogue message the demo names, for the shell's word table.
    pub fn words(&self) -> impl Iterator<Item = &'static str> + '_ {
        [
            self.title,
            self.line,
            self.library,
            self.cite,
            self.end,
            self.present,
            self.end_presentation,
            self.presenter_notes,
            self.replay_scene,
            self.scene,
            self.intro_title,
            self.intro_line,
            self.outro_title,
            self.outro_line,
            self.previous_scene,
            self.next_scene,
            self.library_copy,
            self.choose_library_copy,
            self.library_import_failed,
            self.word_unavailable,
            self.markdown_unavailable,
            self.latex_unavailable,
            self.external_failed,
            self.tour_title,
            self.tour_progress,
            self.tour_done,
            self.reset,
            self.reset_line,
            self.example,
            self.example_line,
            self.example_continue,
        ]
        .into_iter()
        .chain(
            self.tabs
                .iter()
                .flat_map(|tab| {
                    [
                        Some(tab.title),
                        Some(tab.cue),
                        Some(tab.slide_title),
                        Some(tab.slide_line),
                        tab.text,
                        tab.action,
                    ]
                })
                .flatten(),
        )
        .chain(self.explainers.iter().flat_map(|explainer| {
            [explainer.title, explainer.line]
                .into_iter()
                .chain(explainer.steps.iter().flat_map(|step| [step.title, step.line]))
        }))
        .chain(self.steps.iter().flat_map(|step| [step.title, step.hint]))
        .chain(self.conversation.iter().map(|turn| turn.text))
    }
}

/// The settings a demo profile starts with: the sample library, each tab's
/// format, paste on, and nothing that reaches the network or another app.
pub fn settings(library: PathBuf, system: System) -> Settings {
    let mut seeded = Settings::default();
    seeded.portable.schema_version = settings::SCHEMA_VERSION;
    seeded.portable.library = Some(LibrarySetting::Bibtex(library));
    seeded.portable.paste = Some(true);
    seeded.portable.online_actions = Some(false);
    seeded.portable.show_tips = Some(false);
    seeded.portable.small_surprises = Some(false);
    seeded.device.update_checks = Some(false);
    seeded.device.pause_ai = true;
    for tab in demo(system).tabs {
        if let (Some(app), Some(format)) = (tab.app, tab.format) {
            seeded.remember_app_output(
                &AppId {
                    system,
                    id: app.to_owned(),
                },
                format,
            );
        }
    }
    seeded
}

/// Writes a fresh demo profile into `config`, the folder a demo engine runs
/// with as `IBIS_CONFIG_DIR`: the sample library and the picker's settings.
/// Refuses a folder that already holds anything, so it can never replace a
/// person's own settings. From `own`, theirs, it takes only the language and
/// how Ibis looks.
pub fn prepare(config: &Path, source: Option<&Path>, own: &Settings) -> io::Result<()> {
    if !config.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if std::fs::read_dir(config)?.next().is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let imported = source.map(library_copy).transpose()?;
    let (name, bytes) = imported
        .as_deref()
        .map_or((LIBRARY_FILE, SAMPLES.as_bytes()), |copy| (LIBRARY_COPY, copy));
    let library = config.join(name);
    std::fs::write(&library, bytes)?;
    seed_manuscripts(config, bytes)?;
    let profile = config.join(settings::PROFILE);
    std::fs::create_dir(&profile)?;
    let mut seeded = settings(library, crate::SYSTEM);
    seeded.portable.interface_language = own.portable.interface_language.clone();
    seeded.portable.appearance = own.portable.appearance;
    let text = serde_json::to_string_pretty(&seeded).map_err(io::Error::other)?;
    std::fs::write(profile.join("settings.json"), text)
}

/// The library in a folder [`prepare`] filled.
pub fn library_file(folder: &Path) -> Option<PathBuf> {
    [LIBRARY_FILE, LIBRARY_COPY]
        .map(|name| folder.join(name))
        .into_iter()
        .find(|path| path.is_file())
}

/// Where a citation joins what stands before the cursor, as typing it would:
/// after a space behind a word, tight behind an opening bracket or LaTeX's
/// tie. A bibliography entry starts a paragraph of its own.
pub fn separator(before: Option<char>, entry: bool) -> &'static str {
    match before {
        None => "",
        Some(last) if entry => {
            if last == '\n' {
                ""
            } else {
                "\n\n"
            }
        }
        Some(last) if last.is_whitespace() || "([{~".contains(last) => "",
        Some(_) => " ",
    }
}

/// A missing citation to find, and a clean reading list to pack.
fn seed_manuscripts(config: &Path, bytes: &[u8]) -> io::Result<()> {
    let records: Vec<serde_json::Value> = serde_json::from_slice(bytes).map_err(io::Error::other)?;
    let keys: Vec<_> = records
        .iter()
        .filter_map(|record| record["citation-key"].as_str())
        .collect();
    let Some(first) = keys.first() else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    let used: BTreeSet<_> = keys.iter().copied().collect();
    let missing = (0..=keys.len())
        .map(|index| format!("demo-missing-{index}"))
        .find(|key| !used.contains(key.as_str()))
        .ok_or(io::ErrorKind::InvalidData)?;
    // Files read plain text, without isolate marks.
    let draft = crate::catalogue::text(
        "demo-check-manuscript",
        None,
        &[("known", first), ("missing", &missing)],
    )
    .unwrap_or_default();
    std::fs::write(config.join(CHECK_DRAFT), draft)?;
    let citations = keys
        .iter()
        .take(3)
        .map(|key| format!("@{key}"))
        .collect::<Vec<_>>()
        .join("; ");
    let list = crate::catalogue::text("demo-share-manuscript", None, &[("citations", &citations)]).unwrap_or_default();
    std::fs::write(config.join(READING_LIST), list)
}

/// Copy only citable fields. The demo never follows an export's attachments or writes to its source.
fn library_copy(source: &Path) -> io::Result<Vec<u8>> {
    let extension = source.extension().and_then(|value| value.to_str());
    if !extension.is_some_and(|value| {
        ["bib", "json", "csljson"]
            .iter()
            .any(|ext| value.eq_ignore_ascii_case(ext))
    }) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let invalid = |_| io::Error::from(io::ErrorKind::InvalidData);
    let engine = crate::Engine::new().map_err(invalid)?;
    engine
        .open_file(source, &crate::Cancellation::default())
        .map_err(invalid)?;
    let snapshot = engine.snapshot().map_err(invalid)?;
    let mut keys = BTreeSet::new();
    let records: Vec<_> = snapshot
        .objects()
        .iter()
        .enumerate()
        .filter_map(|(index, object)| {
            let LibraryObject::Record(record) = &object.object else {
                return None;
            };
            let fields = CitableFields::for_shared_file(record.csl.to_map());
            let mut fields = fields.plain().clone();
            if fields.is_empty() {
                return None;
            }
            let id = format!("demo-{}", index + 1);
            let key = record
                .citation_keys
                .iter()
                .map(|key| key.value.as_str())
                .find(|key| {
                    !key.is_empty()
                        && key
                            .chars()
                            .all(|character| character.is_alphanumeric() || "-_:.".contains(character))
                })
                .unwrap_or(&id);
            let mut key = key.to_owned();
            while !keys.insert(key.to_lowercase()) {
                key.push('_');
            }
            fields.insert("citation-key".into(), key.into());
            fields.insert("id".into(), id.into());
            Some(fields)
        })
        .collect();
    if records.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let bytes = serde_json::to_vec(&records).map_err(io::Error::other)?;
    if bytes.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::settings::Appearance;

    #[test]
    fn every_step_is_its_own_event_and_names_a_key_or_the_shortcut() {
        for system in [System::Macos, System::Windows, System::Linux] {
            let demo = demo(system);
            let events: std::collections::BTreeSet<_> = demo.steps.iter().map(|step| step.id).collect();
            assert_eq!(events.len(), demo.steps.len());
            assert_eq!(
                demo.steps[0].keys, None,
                "the first step opens Ibis with the person's shortcut"
            );
            if system == System::Macos {
                assert!(demo.steps[1..].iter().all(|step| step.keys.is_some()));
            }
        }
    }

    #[test]
    fn the_talk_shows_each_scene_and_slide_once_between_its_two_slides() {
        for system in [System::Macos, System::Windows, System::Linux] {
            let demo = demo(system);
            let stops = |stop: DemoTalkStop| demo.talk.iter().filter(|other| **other == stop).count();
            assert_eq!(demo.talk[0], DemoTalkStop::Intro);
            assert_eq!(stops(DemoTalkStop::Outro), 1);
            assert!(
                demo.tabs
                    .iter()
                    .all(|tab| stops(DemoTalkStop::Scene { tab: tab.id }) == 1)
            );
            assert!((0..demo.explainers.len()).all(|index| stops(DemoTalkStop::Explainer { index }) == 1));
            assert_eq!(demo.talk.len(), 2 + demo.tabs.len() + demo.explainers.len());
        }
    }

    #[test]
    fn a_citation_joins_the_text_as_typing_would() {
        for (before, entry, joined) in [
            (None, false, ""),
            (Some('d'), false, " "),
            (Some(' '), false, ""),
            (Some('~'), false, ""),
            (Some('('), false, ""),
            (Some('.'), true, "\n\n"),
            (Some('\n'), true, ""),
        ] {
            assert_eq!(separator(before, entry), joined, "{before:?}");
        }
    }

    #[test]
    fn tabs_take_the_formats_welcome_sets_for_their_places() {
        let mac = demo(System::Macos);
        let format = |id| {
            mac.tabs
                .iter()
                .find(|tab| tab.id == id)
                .and_then(|tab| tab.format.clone())
        };
        assert_eq!(format(DemoTabId::Latex).as_deref(), Some("cite"));
        assert_eq!(format(DemoTabId::Markdown).as_deref(), Some("pandoc"));
        assert_eq!(format(DemoTabId::Word).as_deref(), Some(crate::outputs::DEFAULT_STYLE));
        assert_eq!(format(DemoTabId::Ai), None);
        for tab in &mac.tabs {
            if let Some(format) = &tab.format {
                assert!(crate::outputs::find(format).is_some(), "{format}");
            }
        }
        for system in [System::Macos, System::Windows] {
            for tab in demo(system).tabs.iter().filter(|tab| tab.place.is_some()) {
                let app = tab.app.expect("every document tab pastes into an app");
                let id = AppId { system, id: app.into() };
                let listed = ibis_core::destination::lookup(&id).expect("a listed app");
                assert_eq!(listed.safety, ibis_core::destination::PasteSafety::Normal, "{app}");
                assert!(!ibis_core::destination::finds_in_app(&id), "{app}");
            }
        }
    }

    #[test]
    fn a_profile_holds_the_samples_and_each_tab_format() {
        let folder = tempfile::tempdir().unwrap();
        let mut own = settings("/invented/own.bib".into(), crate::SYSTEM);
        own.portable.interface_language = Some("de".into());
        own.portable.appearance = Some(Appearance::Dark);
        prepare(folder.path(), None, &own).unwrap();
        let saved = settings::load(&folder.path().join(settings::PROFILE).join("settings.json"));
        let saved = saved.cites().unwrap();
        assert_eq!(
            saved.portable.library,
            Some(LibrarySetting::Bibtex(folder.path().join(LIBRARY_FILE)))
        );
        assert_eq!(saved.portable.online_actions, Some(false));
        assert_eq!(saved.portable.interface_language.as_deref(), Some("de"));
        assert_eq!(saved.portable.appearance(), Appearance::Dark);
        let latex = demo(crate::SYSTEM)
            .tabs
            .into_iter()
            .find(|tab| tab.id == DemoTabId::Latex);
        let app = AppId {
            system: crate::SYSTEM,
            id: latex.and_then(|tab| tab.app).expect("the LaTeX tab's app").into(),
        };
        assert_eq!(saved.app_output(&app), Some("cite"));
        let samples: Vec<serde_json::Value> =
            serde_json::from_slice(&std::fs::read(folder.path().join(LIBRARY_FILE)).unwrap()).unwrap();
        assert!(!samples.is_empty());
    }

    #[test]
    fn an_imported_demo_copies_references_without_notes_or_attachments() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("invented.bib");
        let text = "@book{vale2024, title={Invented Lanterns}, author={Vale, Mira}, year={2024}, note={An invented private note}, file={/invented/lanterns.pdf}}";
        std::fs::write(&source, text).unwrap();
        let folder = tempfile::tempdir().unwrap();
        prepare(folder.path(), Some(&source), &Settings::default()).unwrap();
        let copy = std::fs::read_to_string(folder.path().join("Demo Library Copy.json")).unwrap();
        assert!(copy.contains("Invented Lanterns"));
        assert!(!copy.contains("private note") && !copy.contains("lanterns.pdf"));
        let check = std::fs::read_to_string(folder.path().join(CHECK_DRAFT)).unwrap();
        assert!(check.contains("[@vale2024]") && check.contains("[@demo-missing-0]"));
        assert_eq!(std::fs::read_to_string(source).unwrap(), text);
    }

    #[test]
    fn a_profile_never_replaces_a_folder_in_use() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("settings.json"), "{}").unwrap();
        assert_eq!(
            prepare(folder.path(), None, &Settings::default()).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            prepare(Path::new("relative"), None, &Settings::default())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
