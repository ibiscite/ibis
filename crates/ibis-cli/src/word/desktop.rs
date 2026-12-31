//! The front Word document on this computer: Apple Events on the Mac, as
//! Zotero's Mac integration drives Word, and COM through the Windows
//! PowerShell that comes with Windows. Every value reaches the scripts as data,
//! never in their source, and a failure names Word's error number only: its
//! message can quote the document.
#[cfg(any(target_os = "macos", windows))]
use ibis_engine::word::{DocField, Document, Edit, InsertionPoint, Problem, Snapshot};
#[cfg(any(target_os = "macos", windows))]
use ibis_engine::{CitationPlace, MoveStep, WordInsertion, WordPlacement, WordStep, plan_word_placement};

#[cfg(any(target_os = "macos", windows))]
#[derive(Default)]
pub(super) struct Offer {
    pub here: Option<ibis_engine::Asked>,
    pub style: Option<String>,
    pub undo: Option<ibis_core::contract::Fingerprint>,
}

#[derive(Clone, serde::Deserialize)]
struct Selection {
    start: i64,
    end: i64,
    enclosing: usize,
    field: Option<Citation>,
}

#[derive(Clone, serde::Deserialize)]
struct Citation {
    /// Outside the opening mark, at the first visible character and outside the end mark.
    before: i64,
    first: i64,
    after: i64,
    /// The paragraph through the displayed citation, including any raised mark.
    through: String,
}

impl Selection {
    /// The first visible position is before the citation. Leave the rest
    /// of the field behind, including its hidden end mark.
    fn point(self, preceding: &mut String) -> Option<i64> {
        // Word can rebuild any enclosing result. Only a lone citation has a safe edge.
        if self.enclosing != usize::from(self.field.is_some()) {
            return None;
        }
        let Some(field) = self.field else {
            return Some(self.end);
        };
        if self.start == self.end && self.end == field.first {
            return Some(field.before);
        }
        *preceding = field.through;
        Some(field.after)
    }
}

#[cfg(any(target_os = "macos", windows, test))]
impl Selection {
    /// Word can report either visible edge just inside the field. Save
    /// the outer edge before reading the document, so the later detached
    /// probe never needs to accept a position inside a field.
    fn outside_edge(&mut self, preceding: &mut String) {
        let Some(field) = &self.field else { return };
        if self.start != self.end || self.end != field.first && self.end != field.after - 1 {
            return;
        }
        if let Some(at) = self.clone().point(preceding) {
            self.start = at;
            self.end = at;
            self.field = None;
            self.enclosing = 0;
        }
    }

    /// Where the citation begins that this stands in, or selects whole. At its edge a
    /// new one goes beside it, as after any other word.
    fn citation(&self) -> Option<i64> {
        let field = self.field.as_ref().filter(|_| self.enclosing == 1)?;
        let last = field.after - 1;
        let within = self.start == self.end && self.start > field.first && self.end < last;
        let whole =
            (self.start == field.before || self.start == field.first) && (self.end == last || self.end == field.after);
        (within || whole && self.start < self.end).then_some(field.before)
    }
}

#[test]
fn only_a_cursor_in_a_citation_or_one_selected_whole_opens_it() {
    let at = |start, end, enclosing| Selection {
        start,
        end,
        enclosing,
        field: Some(Citation {
            before: 10,
            first: 80,
            after: 94,
            through: String::new(),
        }),
    };
    for (start, end) in [(81, 81), (92, 92), (80, 93), (10, 94), (80, 94), (10, 93)] {
        assert_eq!(at(start, end, 1).citation(), Some(10), "{start} to {end}");
    }
    // At its edges, from the words before it, and inside another field.
    for (start, end, enclosing) in [
        (80, 80, 1),
        (93, 93, 1),
        (94, 94, 1),
        (81, 90, 1),
        (80, 92, 1),
        (10, 95, 1),
        (10, 94, 2),
        (3, 90, 1),
        (3, 94, 1),
        (81, 81, 2),
    ] {
        assert_eq!(at(start, end, enclosing).citation(), None, "{start} to {end}");
    }
    let none = Selection {
        start: 5,
        end: 5,
        enclosing: 0,
        field: None,
    };
    assert_eq!(none.citation(), None);
}

#[test]
fn word_pins_only_visible_citation_edges_outside_the_field() {
    for (caret, count, expected, before) in [
        (80, 1, 10, "See "),
        (93, 1, 94, "See (Vale)"),
        (82, 1, 82, "See "),
        (93, 2, 93, "See "),
    ] {
        let mut selection = Selection {
            start: caret,
            end: caret,
            enclosing: count,
            field: Some(Citation {
                before: 10,
                first: 80,
                after: 94,
                through: "See (Vale)".into(),
            }),
        };
        let mut prefix = "See ".to_owned();
        selection.outside_edge(&mut prefix);
        assert_eq!((selection.start, selection.end), (expected, expected));
        assert_eq!(selection.enclosing == 0, expected != caret);
        assert_eq!(prefix, before);
    }
}

#[test]
fn word_spaces_the_new_citation_at_the_edge_where_it_will_land() {
    let place = |start, end, before: &str, through: &str| {
        let selection = Selection {
            start,
            end,
            enclosing: 1,
            field: Some(Citation {
                before: 0,
                first: 80,
                after: 94,
                through: through.into(),
            }),
        };
        let mut text = before.to_owned();
        let point = selection.point(&mut text).unwrap();
        (point, text)
    };
    let shown = "(Marsh, 2017)";
    assert_eq!(place(80, 80, "", shown), (0, String::new()));
    // Inside, just inside the end mark, and the visible result selected.
    for (start, end) in [(81, 81), (93, 93), (80, 93), (0, 93)] {
        let (point, text) = place(start, end, "", shown);
        assert_eq!(point, 94);
        assert_eq!(text, shown);
        assert_eq!(ibis_engine::citation_spaces(&text, "pattern", false).0, " ");
    }
    let (_, raised) = place(81, 81, "", "1\u{2}");
    assert_eq!(ibis_engine::citation_spaces(&raised, "", true).0, " ");
}

#[test]
fn word_refuses_a_citation_inside_an_outer_field_even_when_only_the_outer_is_listed() {
    for enclosing in [1, 2] {
        let selection = Selection {
            start: 81,
            end: 81,
            enclosing,
            field: (enclosing == 2).then(|| Citation {
                before: 10,
                first: 80,
                after: 94,
                through: "(Vale)".into(),
            }),
        };
        assert_eq!(selection.point(&mut String::new()), None);
    }
}

#[test]
fn word_keeps_the_selection_end_outside_citations() {
    // Before the field, between touching fields and a whole field selected.
    for (start, end) in [(0, 0), (94, 94), (0, 94)] {
        let selection = Selection {
            start,
            end,
            enclosing: 0,
            field: None,
        };
        let mut text = "kept".to_owned();
        assert_eq!(selection.point(&mut text), Some(end));
        assert_eq!(text, "kept");
    }
}

#[cfg(any(target_os = "macos", windows))]
/// A list's code remembers the heading that comes with it.
fn headed(at: &WordPlacement, insert: &mut WordInsertion) -> Result<(), Problem> {
    if matches!(insert, WordInsertion::Bibliography { .. })
        && let Some(WordStep::InsertField { code: placed, .. }) = placement(at, insert.clone())?.pop()
        && let WordInsertion::Bibliography { code, .. } = insert
    {
        *code = placed;
    }
    Ok(())
}

#[cfg(any(target_os = "macos", windows))]
fn placement(at: &WordPlacement, insert: WordInsertion) -> Result<Vec<WordStep>, Problem> {
    plan_word_placement(at, insert).ok_or(Problem::NoDocument)
}

/// The host supplies a position for this reading only. Pending fields
/// have no code or words on disk until the final result is ready.
#[cfg(target_os = "macos")]
pub(crate) use mac::Word;
#[cfg(windows)]
pub(crate) use windows::Word;

#[cfg(any(target_os = "macos", windows))]
#[test]
fn the_desktop_names_what_it_kept_in_place() {
    use ibis_engine::word::{HeldBy, Left};
    let said = |cause| {
        let left = Left {
            kept: ibis_engine::KeptField {
                id: "b1".into(),
                reason: ibis_engine::KeptReason::Held,
                correction: None,
            },
            cause,
            original: None,
        };
        super::held_words(&[left])
    };
    let mut list: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_str(include_str!("../../../../fixtures/held.json")).unwrap();
    list.remove("about").unwrap();
    for (name, _) in list {
        let cause: HeldBy = serde_json::from_value(name.as_str().into()).unwrap();
        let words = said(Some(cause));
        assert_eq!(words.len(), 1);
        assert_ne!(words, said(None), "{name}");
        let named = if cause == HeldBy::Revision {
            "tracked change"
        } else {
            &name
        };
        assert!(words[0].contains(named), "{words:?}");
    }
}

/// What the Mac's scripts are asked and answer when citations change place.
/// A note is named `n3` or `e1`, as in the ids of its fields.
#[cfg(any(target_os = "macos", test))]
mod moves {
    use ibis_engine::{CitationPlace, MoveStep};

    /// How many places one script handles.
    #[cfg(target_os = "macos")]
    pub(super) const AT_ONCE: usize = 10;
    /// Between the parts of an answer. Word's text can hold the control
    /// characters alone: they are its special hyphens.
    pub(super) const UNIT: &str = "\u{1f}ibis\u{1f}";
    pub(super) const RECORD: &str = "\u{1e}ibis\u{1e}";

    /// Each citation of the text by itself, or a note's together.
    pub(super) fn by_place(notes: bool, ids: &[String]) -> Vec<Vec<String>> {
        ids.chunk_by(|a, b| !notes && note(a) == note(b))
            .map(<[String]>::to_vec)
            .collect()
    }

    fn note(id: &str) -> &str {
        id.split_once('.').map_or(id, |(note, _)| note)
    }

    fn field(id: &str) -> &str {
        id.split_once('.').map_or("", |(_, field)| field)
    }

    /// A place's kind, number and the fields that would leave it.
    pub(super) fn asked(ids: &[String]) -> [String; 3] {
        let (kind, number) = ids.first().map_or("", |id| note(id)).split_at(1);
        let fields: Vec<_> = ids.iter().map(|id| field(id)).collect();
        [kind.into(), number.into(), fields.join(",")]
    }

    /// Each place as measured, with what tells whether it is still the same:
    /// its field's code, or its note's text and codes.
    pub(super) fn measured(places: &[Vec<String>], reply: &str) -> Option<Vec<(CitationPlace, String)>> {
        let mut records = reply.split(RECORD);
        places
            .iter()
            .map(|ids| {
                let mut parts = records.next()?.split(UNIT);
                let mut place = CitationPlace {
                    ids: ids.clone(),
                    before: parts.next()?.into(),
                    notes_before: parts.next()?.parse().ok()?,
                    ..CitationPlace::default()
                };
                let first = parts.next()?;
                if first.is_empty() || ids[0].starts_with('b') {
                    return Some((place, first.to_owned()));
                }
                let fields = first;
                let objects = parts.next()?;
                let mut outside = parts.next()?.to_owned();
                let state = parts.next()?.to_owned();
                for _ in ids {
                    // Taking each result out once leaves exactly the characters
                    // around them, even when the prose repeats a citation.
                    outside = outside.replacen(parts.next()?, "", 1);
                }
                let only_these = fields.parse() == Ok(ids.len()) && objects == "0";
                place.outside = only_these.then_some(outside);
                Some((place, state))
            })
            .collect()
    }

    /// The steps as the script reads them. A citation moves only while its
    /// place still holds what was measured.
    pub(super) fn arguments(steps: &[MoveStep], moving: &[(CitationPlace, String)]) -> Option<Vec<String>> {
        let mut args = Vec::new();
        let said = |ids: &[String]| {
            moving
                .iter()
                .find(|(place, _)| place.ids == ids)
                .map(|(_, said)| said.clone())
        };
        for step in steps {
            match step {
                MoveStep::ToNote { id, remove } => {
                    let said = said(std::slice::from_ref(id))?;
                    args.extend(["to-note".into(), id.get(1..)?.to_owned(), remove.clone(), said]);
                }
                MoveStep::ToText { citations } => {
                    let ids: Vec<_> = citations.iter().map(|one| one.id.clone()).collect();
                    let [kind, number, _] = asked(&ids);
                    args.extend(["to-text".into(), kind, number, said(&ids)?, ids.len().to_string()]);
                    for one in citations {
                        args.extend([one.before.clone(), field(&one.id).to_owned()]);
                    }
                }
            }
        }
        Some(args)
    }

    #[test]
    fn scripts_measure_each_note_once_and_get_the_engines_steps() {
        let ids = ["n1.1", "n1.3", "e1.1"].map(str::to_owned);
        let places = by_place(false, &ids);
        assert_eq!(places, [vec!["n1.1".to_owned(), "n1.3".into()], vec!["e1.1".into()]]);
        assert_eq!(asked(&places[0]), ["n", "1", "1,3"]);
        // A nonbreaking hyphen is one of Word's control characters.
        let reply = [
            ["text", "0", "2", "0", "\u{2} (Vale); (Fen)", "state", "(Vale)", "(Fen)"].join(UNIT),
            ["", "1", "1", "0", "\u{2} See well\u{1e}known (Vale)", "other", "(Vale)"].join(UNIT),
        ]
        .map(|record| record + RECORD)
        .concat();
        let moving = measured(&places, &reply).unwrap();
        assert_eq!([moving[0].0.notes_before, moving[1].0.notes_before], [0, 1]);
        assert_eq!(moving[0].0.outside.as_deref(), Some("\u{2} ; "));
        assert_eq!(moving[1].0.outside.as_deref(), Some("\u{2} See well\u{1e}known "));
        let steps = [MoveStep::ToText {
            citations: ["n1.1", "n1.3"]
                .map(|id| ibis_engine::SpacedCitation {
                    id: id.into(),
                    before: " ".into(),
                })
                .into(),
        }];
        assert_eq!(
            arguments(&steps, &moving).unwrap(),
            ["to-text", "n", "1", "state", "2", " ", "1", " ", "3"]
        );
        let body = by_place(true, &["b2".to_owned(), "b3".into()]);
        let moving = measured(
            &body,
            &format!("the way {UNIT}0{UNIT}one{RECORD}(Vale, 2024) {UNIT}2{UNIT}two{RECORD}"),
        )
        .unwrap();
        let steps = ["b3", "b2"].map(|id| MoveStep::ToNote {
            id: id.into(),
            remove: " ".into(),
        });
        assert_eq!(
            arguments(&steps, &moving).unwrap(),
            ["to-note", "3", " ", "two", "to-note", "2", " ", "one"]
        );
        assert_eq!(measured(&body, ""), None);
    }
}

/// A field includes the mark before its code and the one after its result.
/// Count each overlap separately, even a deletion inside another author's.
#[cfg(any(target_os = "macos", test))]
fn revision_state(changes: &[(i64, i64, i64)], begin: i64, lo: i64, hi: i64) -> (bool, bool) {
    let mut deleted = false;
    let mut totals = [0, 0];
    for &(kind, start, end) in changes {
        let group = match kind {
            2 | 14 => 0,
            1 | 15 => 1,
            _ => continue,
        };
        deleted |= group == 0 && start <= begin && end > hi;
        totals[group] += (end.min(hi) - start.max(lo)).max(0);
    }
    (deleted, totals.into_iter().any(|n| n > 0 && n < hi - lo))
}

/// A script that stops by itself once `timeout` is over, also after the process
/// that watches it has died, and marks the end of its answer. The time is all of
/// it: a script stopped early leaves the rest of a long paper with old numbers.
#[cfg(any(target_os = "macos", test))]
fn bounded(source: &str, marker: &str, timeout: std::time::Duration) -> String {
    let seconds = timeout.as_secs().max(1);
    // Also bound the orphan if the process running the watchdog dies.
    let mut source_with_checks = String::new();
    for line in source.lines() {
        source_with_checks.push_str(line);
        source_with_checks.push('\n');
        if line.trim_start().starts_with("repeat ") || line.starts_with("on writeField") {
            source_with_checks.push_str("    my checkDeadline()\n");
        }
    }
    let source = source_with_checks;
    let handler = source
        .replacen("on run argv", "on ibisAction(argv)", 1)
        .replacen("end run", "end ibisAction", 1);
    format!(
        r#"property ibisLimit : missing value
on checkDeadline()
  if (current date) ≥ ibisLimit then error number -1712
end checkDeadline
{handler}
on run argv
  try
    set ibisLimit to (current date) + {seconds}
    with timeout of {seconds} seconds
      set ibisText to my ibisAction(argv)
    end timeout
    return "ok:" & ibisText & "{marker}"
  on error number errorNumber
    return "error:" & (errorNumber as text) & "{marker}"
  end try
end run
"#
    )
}

#[test]
fn a_long_paper_gets_all_the_time_its_changes_were_given() {
    let time = std::time::Duration::from_secs(2030);
    let script = bounded("on run argv\n  repeat 2 times\n  end repeat\nend run", "end", time);
    assert!(script.contains("set ibisLimit to (current date) + 2030\n"), "{script}");
    assert!(script.contains("with timeout of 2030 seconds\n"), "{script}");
    assert!(
        script.contains("  repeat 2 times\n    my checkDeadline()\n"),
        "{script}"
    );
}

/// Word can still turn Track Changes off after Ibis stopped waiting for that.
#[cfg(any(target_os = "macos", test))]
fn pause_failed(problem: ibis_engine::word::Problem) -> ibis_engine::word::Problem {
    use ibis_engine::word::Problem;
    match problem {
        Problem::ChangeUnconfirmed => Problem::TrackingOff,
        problem => problem,
    }
}

#[test]
fn an_unanswered_pause_says_that_track_changes_may_be_off() {
    use ibis_engine::word::Problem;
    assert_eq!(pause_failed(Problem::ChangeUnconfirmed), Problem::TrackingOff);
    assert_eq!(pause_failed(Problem::Protected), Problem::Protected);
}

#[cfg(target_os = "macos")]
mod mac {
    mod apple_events;
    mod read;

    use super::*;
    use ibis_engine::{WordParagraph, WordSelection};
    use ibis_sources::adapter::{ChildError, run_until_marker};
    use std::path::Path;
    use std::process::Command;
    use std::time::Duration;

    const SCRIPT_TIMEOUT: Duration = Duration::from_secs(30);
    /// Added for every citation or formatted piece a script changes: to stop
    /// the script on the way leaves half a change in the document.
    const EACH_TIME: Duration = Duration::from_secs(2);
    const SCRIPT_STDOUT: u64 = 64 * 1024 * 1024;

    #[derive(Clone, Copy)]
    enum ScriptKind {
        Read,
        Change,
    }

    impl ScriptKind {
        fn timeout(self) -> Problem {
            match self {
                Self::Read => Problem::ReadTimedOut,
                Self::Change => Problem::ChangeUnconfirmed,
            }
        }
    }

    /// Word for Mac. Apple Events read the fields. Scripts place and change them.
    pub(crate) struct Word {
        bound: Option<read::Bound>,
        token: String,
        resumed: bool,
        stopped: bool,
        unplaced_comment: bool,
        expected_path: String,
        expected_title: String,
        /// Armed only by the live range check for a return to a style.
        plain_prefs: Option<String>,
        /// A reading made while the person still chooses.
        ahead: Option<read::Reading>,
        last: Option<read::Survey>,
        opening: Option<String>,
        left: Option<InsertionPoint>,
        pinned: bool,
        story: String,
        story_length: Option<i64>,
        hit: Option<String>,
        preceding_fields: Option<i64>,
        offered: bool,
        selection: Option<(Selection, WordPlacement)>,
        /// The citations a restyle would move, and what their notes said.
        moving: Vec<(CitationPlace, String)>,
        pending: Option<(Snapshot, WordInsertion)>,
    }

    impl Word {
        pub(crate) fn front(expected: Option<&Path>, title: Option<&str>) -> Result<Self, Problem> {
            let expected_path = match expected {
                Some(path) if path.is_absolute() => path.to_str().ok_or(Problem::NoDocument)?.to_owned(),
                Some(_) => return Err(Problem::NoDocument),
                None => String::new(),
            };
            Ok(Self {
                bound: None,
                token: String::new(),
                resumed: false,
                stopped: false,
                unplaced_comment: false,
                expected_path,
                plain_prefs: None,
                expected_title: title.unwrap_or_default().into(),
                ahead: None,
                last: None,
                opening: None,
                left: None,
                pinned: false,
                story: String::new(),
                story_length: None,
                hit: None,
                preceding_fields: None,
                offered: false,
                selection: None,
                moving: Vec::new(),
                pending: None,
            })
        }
    }

    impl Word {
        fn check_foreground(&self) -> Result<(), Problem> {
            if self.expected_path.is_empty() && self.expected_title.is_empty() {
                return Ok(());
            }
            let word = objc2::rc::autoreleasepool(|_| {
                objc2_app_kit::NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .and_then(|app| app.bundleIdentifier())
                    .is_some_and(|id| id.to_string().eq_ignore_ascii_case("com.microsoft.Word"))
            });
            if word { Ok(()) } else { Err(Problem::Switched) }
        }

        pub(crate) fn writing<T>(&mut self, work: impl FnOnce(&mut Self) -> Result<T, Problem>) -> Result<T, Problem> {
            self.stopped = self.interrupted()?;
            self.resumed = false;
            self.token.clear();
            work(self)
        }

        pub(crate) fn notice(&self) -> Option<String> {
            let text = |key| ibis_engine::catalogue::text(key, None, &[]);
            let mut parts = Vec::new();
            if self.stopped {
                parts.push(text("word-write-interrupted")?);
            }
            if self.unplaced_comment {
                parts.push(text("word-unplaced-comment")?);
            }
            if self.resumed {
                parts.push(text("word-tracking-resumed")?);
            }
            (!parts.is_empty()).then(|| parts.join(" "))
        }

        // Only this invocation knows the token that accompanied the pause.
        // A marker from another invocation is evidence, never an instruction.
        fn mark(&mut self, action: &str) -> Result<bool, Problem> {
            let bound = self.bound.as_ref().ok_or(Problem::NoDocument)?;
            if self.token.is_empty() {
                self.token = nonce().map_err(|_| Problem::Changed)?;
            }
            let reply = osascript(
                &format!("{BOUND_DOCUMENT}{MARK}{TRACK}"),
                &[&bound.name, &bound.file, &self.token, action],
                ScriptKind::Change,
            )?;
            Ok(reply == "1")
        }

        fn untracked<T>(&mut self, work: impl FnOnce(&mut Self) -> Result<T, Problem>) -> Result<T, Problem> {
            let tracked = self.mark("pause").map_err(pause_failed)?;
            let done = work(self);
            if tracked {
                if !(0..2).any(|_| self.mark("resume") == Ok(true)) {
                    return Err(Problem::TrackingOff);
                }
                self.resumed = true;
            }
            done
        }

        /// Runs a script that starts from [`EDITABLE`] on this document.
        fn on_document(
            &self,
            time: Duration,
            source: &str,
            args: &[String],
            kind: ScriptKind,
        ) -> Result<String, Problem> {
            let bound = self.bound.as_ref().ok_or(Problem::NoDocument)?;
            let (name, window) = (bound.name.as_str(), bound.window.as_str());
            let mut all = vec![name, &self.expected_path, window];
            all.extend(args.iter().map(String::as_str));
            osascript_within(time, source, &all, kind)
        }
    }

    /// How long a script may take that changes so many citations and pieces.
    fn time_for(changes: usize) -> Duration {
        SCRIPT_TIMEOUT.saturating_add(EACH_TIME.saturating_mul(u32::try_from(changes).unwrap_or(u32::MAX)))
    }

    fn osascript(source: &str, args: &[&str], kind: ScriptKind) -> Result<String, Problem> {
        osascript_within(SCRIPT_TIMEOUT, source, args, kind)
    }

    fn osascript_within(time: Duration, source: &str, args: &[&str], kind: ScriptKind) -> Result<String, Problem> {
        #[cfg(test)]
        if compiling::only(source) {
            return Ok(String::new());
        }
        let mut command = Command::new("/usr/bin/osascript");
        command.arg("-").args(args);
        run_script(command, source, time, kind)
    }

    fn nonce() -> std::io::Result<String> {
        use std::io::Read;
        let mut bytes = [0; 16];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        Ok(format!("IBIS-{:032x}", u128::from_ne_bytes(bytes)))
    }

    /// The answer of a script, which always returns text. Its end is marked,
    /// because a slow network drive can keep `osascript` from ending for many
    /// seconds after it has answered, on a Mac that has one mounted.
    fn run_script(command: Command, source: &str, timeout: Duration, kind: ScriptKind) -> Result<String, Problem> {
        let failed = match kind {
            ScriptKind::Read => Problem::Word(None),
            ScriptKind::Change => Problem::ChangeUnconfirmed,
        };
        let marker = nonce().map_err(|_| failed.clone())?;
        let script = bounded(source, &marker, timeout);
        // Include osascript's own newline in the frame, preserving every script newline.
        let end = format!("{marker}\n");
        let output = run_until_marker(
            command,
            script.as_bytes(),
            timeout,
            SCRIPT_STDOUT + end.len() as u64 + 2,
            end.as_bytes(),
        )
        .map_err(|error| {
            if error == ChildError::TimedOut {
                kind.timeout()
            } else {
                failed.clone()
            }
        })?;
        let reply = String::from_utf8_lossy(&output);
        if let Some(text) = reply.strip_prefix("ok:") {
            return Ok(text.to_owned());
        }
        let number = reply.strip_prefix("error:").and_then(|number| number.parse().ok());
        Err(number.map_or(failed, |number| problem(number, kind)))
    }

    /// Why a script failed, from its AppleScript error number.
    fn problem(code: i64, kind: ScriptKind) -> Problem {
        match code {
            -600 => Problem::NoDocument,
            -128 => Problem::Changed,
            // The scripts' own numbers, below.
            9001 => Problem::Selection,
            9002 => Problem::Protected,
            9003 => Problem::Halfway,
            -1712 => kind.timeout(),
            -1743 => Problem::Automation,
            code => Problem::Word(Some(code)),
        }
    }

    #[test]
    fn no_script_compares_text_among_words_own_terms() {
        for source in [include_str!("desktop.rs"), include_str!("desktop/mac/read.rs")] {
            let mut in_word = false;
            for line in source.lines().map(str::trim) {
                in_word = line == "tell application \"Microsoft Word\"" || in_word && line != "end tell";
                assert!(!(in_word && line.starts_with("considering ")), "{line}");
            }
        }
    }

    // An empty range's content is missing value in Word; it is read as "".
    const PLAIN: &str = r#"
on shownText(v)
  if v is missing value then return ""
  return v
end shownText"#;

    // Word has words of its own for case and hyphens: inside a `tell` to Word
    // such a comparison does not even compile, and nothing of the script runs.
    const BOUND_DOCUMENT: &str = r#"
on isSame(a, b)
  considering case, diacriticals, hyphens, punctuation and white space
    return a is b
  end considering
end isSame
on checkBoundDocument(d, expectedPath)
  if expectedPath is "" then return
  tell application "Microsoft Word" to set observedPath to full name of d
  considering case, diacriticals, hyphens, punctuation and white space
    if observedPath is expectedPath then return
    set expectedAlias to ((POSIX file expectedPath) as alias) as text
    if observedPath is not expectedAlias then error number -600
  end considering
end checkBoundDocument"#;

    const MARK: &str = r#"
on startMark(d, tokenValue)
  tell application "Microsoft Word"
      try
        set variable value of variable "IBIS_WRITING" of d to tokenValue
      on error
        make new variable at d with properties {name:"IBIS_WRITING", variable value:tokenValue}
      end try
  end tell
end startMark

on finishMark(d, tokenValue)
  tell application "Microsoft Word"
    if my isSame(variable value of variable "IBIS_WRITING" of d, tokenValue) then delete variable "IBIS_WRITING" of d
  end tell
end finishMark"#;

    const TRACK: &str = r#"
on run argv
  set {docName, fileNameAtOpen, tokenValue, actionName} to argv
  tell application "Microsoft Word"
    set d to document docName
    if not my isSame(full name of d, fileNameAtOpen) then error number -128
    if actionName is "resume" then
      if not my isSame(variable value of variable "IBIS_WRITING" of d, tokenValue) then error number -128
      set track revisions of d to true
      if track revisions of d then
        my finishMark(d, tokenValue)
        return "1"
      end if
    else
      if read only of d or protection type of d is not no document protection then error number 9002
      if actionName is "pause" and (track revisions of d) then
        my startMark(d, tokenValue)
        if not my isSame(variable value of variable "IBIS_WRITING" of d, tokenValue) then error number -128
        set track revisions of d to false
        if track revisions of d then error number -128
        return "1"
      end if
    end if
  end tell
  return ""
end run"#;

    // Whether one tracked change holds a whole range: a deletion, or an
    // insertion. Moved text is deleted in one place and inserted in another.
    // A note range does not implement Word comments. Check the live
    // placement again inside the script that will delete or replace it.
    const REVISION_COUNT: &str = r#"
on hasComment(r)
  try
    tell application "Microsoft Word"
      set d to active document
      set total to count of Word comments of d
      if total is 0 then return false
      set storyKind to story type of r
      set lo to start of content of r
      set hi to end of content of r
      repeat with i from 1 to total
        set span to scope of Word comment i of d
        if (story type of span) is storyKind then
          if (start of content of span) < hi and (end of content of span) > lo then return true
        end if
      end repeat
      return false
    end tell
  on error number failureNumber
    if failureNumber is -1712 then error number failureNumber
    return true
  end try
end hasComment

-- Word can report zero for a range's revision count even when it returns
-- revisions for that range. An empty collection raises -1728 on enumeration.
on revisionCount(r)
  tell application "Microsoft Word"
    if not (exists revision 1 of r) then return 0
    return length of (get every revision of r)
  end tell
end revisionCount"#;

    const TRACKED_AS: &str = r#"
on trackedAs(r, lo, hi, asDeleted)
  try
    tell application "Microsoft Word"
      repeat with k from 1 to (my revisionCount(r))
        set v to revision k of r
        -- `sort` is one of Word's own commands: it can't be set here.
        set changeType to revision type of v
        if asDeleted then
          set fits to (changeType is revision delete or changeType is revision move from)
        else
          set fits to (changeType is revision insert or changeType is revision move to)
        end if
        if fits then
          set span to text object of v
          if (start of content of span) is less than or equal to lo and (end of content of span) is greater than or equal to hi then return true
        end if
      end repeat
    end tell
  on error number failureNumber
    -- If even the range query fails, stop the read.
    if asDeleted then error number failureNumber
  end try
  return false
end trackedAs

on rangeState(f)
  try
    if my isDeleted(f) then return "deleted"
    return my heldText(f)
  on error
    -- A range Word cannot inspect must not be overwritten.
    return "held"
  end try
end rangeState

-- A citation the person deleted is gone, though Word still counts it.
on isDeleted(f)
  tell application "Microsoft Word"
    set r to field code of f
    set lo to (start of content of r) - 1
    set hi to (end of content of result range of f) + 1
  end tell
  return my trackedAs(r, lo, hi, true)
end isDeleted

-- Whether a part of a citation's text waits to be accepted or rejected. Ibis
-- would write over that part. One only inserted whole is not held.
on heldText(f)
  set takenOut to 0
  set putIn to 0
  set wholeLength to 0
  tell application "Microsoft Word"
    set r to result range of f
    if my hasComment(r) then return "held"
    set lo to start of content of r
    set hi to end of content of r
    set wholeLength to hi - lo
    repeat with k from 1 to (my revisionCount(r))
      set v to revision k of r
      set changeType to revision type of v
      set span to text object of v
      set partStart to start of content of span
      set partEnd to end of content of span
      if partStart < lo then set partStart to lo
      if partEnd > hi then set partEnd to hi
      if partEnd > partStart then
        if changeType is revision delete or changeType is revision move from then
          set takenOut to takenOut + partEnd - partStart
        else if changeType is revision insert or changeType is revision move to then
          set putIn to putIn + partEnd - partStart
        end if
      end if
    end repeat
  end tell
  if (takenOut > 0 and takenOut < wholeLength) or (putIn > 0 and putIn < wholeLength) then return "held"
  return ""
end heldText"#;

    // Word for Mac will not delete a document property (error -1708), so each
    // piece is overwritten or made, and a piece the new preferences no longer
    // need is left empty: the pieces still join to the same preferences.
    const WRITE_PREFS: &str = r#"
on writePreferences(d, pieces)
  tell application "Microsoft Word"
    set wanted to {}
    repeat with i from 1 to (count of pieces) by 2
      set end of wanted to item i of pieces
    end repeat
    repeat with i from 1 to (count of custom document properties of d)
      set p to custom document property i of d
      if name of p starts with "ZOTERO_PREF_" and (name of p) is not in wanted then set value of p to ""
    end repeat
    repeat with i from 1 to (count of pieces) by 2
      try
        set value of custom document property (item i of pieces) of d to item (i + 1) of pieces
      on error
        make new custom document property at d with properties {name:item i of pieces, value:item (i + 1) of pieces}
      end try
    end repeat
  end tell
end writePreferences"#;

    // Word gives no usable reference to a field it has just made (Zotero says
    // the same), so the new one is found again where it was made: the first
    // field of a new footnote, or the field at the selection in the text.
    const PLACEMENT: &str = r#"
on storySize(d, storyKind)
  tell application "Microsoft Word"
    if storyKind is main text story then return end of content of text object of d
    if storyKind is footnotes story then return end of content of text object of last footnote of d
    if storyKind is endnotes story then return end of content of text object of last endnote of d
    error number 9001
  end tell
end storySize

on locationData(argv)
  set {docName, expectedPath, expectedWindow, includeOutline} to items 1 thru 4 of argv
  set unitSep to (string id 31) & "ibis" & (string id 31)
  set recordSep to (string id 30) & "ibis" & (string id 30)
  tell application "Microsoft Word"
    set d to active document
    if name of d is not docName or (id of active window as text) is not expectedWindow then error number -128
    my checkBoundDocument(d, expectedPath)
    if read only of d or protection type of d is not no document protection then error number 9002
    set pinned to (count of argv) is 6
    if pinned then
      set selectionEnd to item 6 of argv as integer
      set selectionStart to selectionEnd
      set savedStory to item 5 of argv
      set storyKind to main text story
      if savedStory starts with "n" then set storyKind to footnotes story
      if savedStory starts with "e" then set storyKind to endnotes story
    else
      -- Do not pair a caret from one keystroke with the size after the next.
      repeat with attemptNumber from 1 to 5
        set storyKind to story type of selection
        set storySizeBefore to my storySize(d, storyKind)
        set selectionStart to selection start of selection
        set selectionEnd to selection end of selection
        if storySizeBefore is (my storySize(d, storyKind)) and storyKind is (story type of selection) then exit repeat
        if attemptNumber is 5 then error number -128
      end repeat
    end if
    set storyID to ""
    set bucket to d
    if storyKind is main text story then
      if selectionEnd ≥ (end of content of text object of d) then error number -128
      set here to paragraph 1 of (create range d start selectionEnd end selectionEnd)
      set hereStart to start of content of text object of here
      set hereEnd to end of content of text object of here
    else
      if includeOutline is "1" then error number 9001
      if storyKind is footnotes story then
        set noteKind to "n"
        set totalNotes to count of footnotes of d
      else if storyKind is endnotes story then
        set noteKind to "e"
        set totalNotes to count of endnotes of d
      else
        error number 9001
      end if
      repeat with j from 1 to totalNotes
        set bucket to text object of (my noteOf(d, noteKind, j))
        set hereStart to start of content of bucket
        if hereStart ≤ selectionStart and selectionEnd ≤ (end of content of bucket) then
          set storyID to noteKind & j
          exit repeat
        end if
      end repeat
      if storyID is "" then error number 9001
    end if
    set prefixEnd to selectionEnd
    set out to "T" & unitSep & storyID & recordSep
    if not pinned then set out to out & "D" & unitSep & storySizeBefore & recordSep
    set enclosing to 0
    -- Closing positions are ordered only outside fields. Inside one,
    -- count every enclosing field, even across an earlier nested result.
    set withinField to true
    if storyID is "" then
      set checking to create range d start selectionEnd end selectionEnd
      set withinField to ((get range information checking information type in field code) as text) is "true" or ((get range information checking information type in field result) as text) is "true"
    end if
    set followingText to ""
    set totalFields to count of fields of bucket
    set lo to 1
    set hi to totalFields + 1
    if withinField or (totalFields > 0 and (start of content of field code of field 1 of bucket) > selectionEnd) then set hi to 1
    repeat while lo < hi
      set midIndex to (lo + hi) div 2
      if (end of content of result range of field midIndex of bucket) + 1 < selectionEnd then
        set lo to midIndex + 1
      else
        set hi to midIndex
      end if
    end repeat
    set precedingFields to lo - 1
    repeat with k from lo to totalFields
      set f to field k of bucket
      set codeStart to start of content of field code of f
      if codeStart is selectionEnd + 1 or (codeStart ≤ selectionEnd and (start of content of result range of f) is selectionEnd) then
        if (content of field code of f) contains "ZOTERO_ITEM" and (superscript of font object of result range of f) is true then set followingText to string id 2
      end if
      if codeStart > selectionEnd then exit repeat
      set resultEnd to end of content of result range of f
      if selectionEnd ≥ resultEnd + 1 then set precedingFields to k
      if selectionEnd = resultEnd + 1 and selectionStart < selectionEnd and selectionStart ≥ codeStart - 1 and includeOutline is "0" and codeStart > hereStart then
        -- A citation selected whole, with its closing mark, is still that citation.
        set c to content of field code of f
        set whole to c starts with " ADDIN ZOTERO_ITEM " or c starts with "ADDIN ZOTERO_ITEM " or c starts with " ZOTERO_ITEM " or c starts with "ZOTERO_ITEM "
      else
        set whole to false
      end if
      if selectionEnd ≤ resultEnd or whole then
        set enclosing to enclosing + 1
        if includeOutline is "0" and codeStart > hereStart then
          set c to content of field code of f
          if c starts with " ADDIN ZOTERO_ITEM " or c starts with "ADDIN ZOTERO_ITEM " or c starts with " ZOTERO_ITEM " or c starts with "ZOTERO_ITEM " then
            set prefixEnd to codeStart - 1
            set throughField to my beforePoint(d, bucket, storyID, hereStart, resultEnd + 1)
            if storyID is not "" then set out to out & "I" & unitSep & storyID & "." & k & recordSep
            set out to out & "F" & unitSep & prefixEnd & unitSep & (start of content of result range of f) & unitSep & (resultEnd + 1) & unitSep & throughField & recordSep
          end if
        end if
      end if
    end repeat
    if not pinned then set out to out & "A" & unitSep & followingText & recordSep
    if selectionStart < selectionEnd and enclosing is 0 and selectionStart ≥ hereStart then
      set out to out & "L" & unitSep & my beforePoint(d, bucket, storyID, hereStart, selectionStart) & recordSep
    end if
    set out to out & "O" & unitSep & precedingFields & recordSep
    set out to out & "E" & unitSep & enclosing & recordSep
    set out to out & "S" & unitSep & selectionStart & unitSep & selectionEnd & unitSep & my beforePoint(d, bucket, storyID, hereStart, prefixEnd) & recordSep
    if pinned then return out
    if storyID is not "" then return out & "C" & unitSep & "0" & unitSep & unitSep & my shownText(content of bucket) & recordSep
    set out to out & "C" & unitSep & my paragraphData(here, unitSep, includeOutline) & recordSep
    if hereStart > 0 then
      set priorPoint to hereStart - 1
      set prior to paragraph 1 of (create range d start priorPoint end priorPoint)
      set out to out & "P" & unitSep & my paragraphData(prior, unitSep, includeOutline) & recordSep
    end if
    if hereEnd < (end of content of text object of d) then
      set followingParagraph to paragraph 1 of (create range d start hereEnd end hereEnd)
      set out to out & "N" & unitSep & my paragraphData(followingParagraph, unitSep, includeOutline) & recordSep
    end if
    if includeOutline is "1" then
      set paragraphsInDocument to paragraphs of d
      repeat with one in paragraphsInDocument
        if outline level of one is not outline level body text then set out to out & "H" & unitSep & my paragraphData(one, unitSep, includeOutline) & recordSep
      end repeat
    end if
    return out
  end tell
end locationData

on beforePoint(d, bucket, storyID, hereStart, p)
  tell application "Microsoft Word"
    if storyID is "" then
      set r to create range d start hereStart end p
      set shown to my shownText(content of r)
    else
      set n to my noteOffset(bucket, p)
      if n is 0 then return ""
      set noteText to content of bucket
      set shown to text 1 thru n of noteText
      set r to bucket
    end if
    if my endsRaised(r, p) then set shown to shown & (string id 2)
    return shown
  end tell
end beforePoint

-- Whether a raised citation ends there. The text then ends in a note's mark, so
-- the next number stays apart from it: 1 and 2 would read as 12.
on endsRaised(r, caret)
  try
    tell application "Microsoft Word"
      set total to count of fields of r
      if total is 0 then return false
      repeat with k from total to 1 by -1
        set f to field k of r
        if (start of content of field code of f) ≤ caret then exit repeat
      end repeat
      if content of field code of f does not contain "ZOTERO_ITEM" then return false
      set resultEnd to end of content of result range of f
      -- An arrow key can leave Word's cursor before the field's own end.
      if caret is less than resultEnd or caret is greater than resultEnd + 1 then return false
      return (superscript of font object of (result range of f)) is true
    end tell
  end try
  return false
end endsRaised

on paragraphData(p, sep, includeOutline)
  tell application "Microsoft Word"
    if includeOutline is "0" then return "0" & sep & sep & (my shownText(content of text object of p))
    set levels to {outline level1, outline level2, outline level3, outline level4, outline level5, outline level6, outline level7, outline level8, outline level9}
    set depth to 0
    set levelOfParagraph to outline level of p
    repeat with i from 1 to 9
      if levelOfParagraph is item i of levels then
        set depth to i
        exit repeat
      end if
    end repeat
    set styleName to ""
    try
      set styleName to style of p as text
    end try
    return (depth as text) & sep & styleName & sep & (my shownText(content of text object of p))
  end tell
end paragraphData"#;

    // The script executes the placement plan after it checks the window and
    // selection again. All strings and built-in style ids arrive as data.
    const INSERT: &str = r#"
  set {docName, expectedPath, expectedWindow, includeOutline, opening, storyID, pointText, readyText, pieceCount} to items 1 thru 9 of argv
  set lastPref to 9 + (pieceCount as integer)
  set d to my editableDocument(argv)
  set p to pointText as integer
  set gapText to ""
  set probe to items 1 thru 4 of argv
  if includeOutline is "p" then set probe to {docName, expectedPath, expectedWindow, "0", storyID, pointText}
  if not my isSame(my locationData(probe), opening) then error number -128
  tell application "Microsoft Word"
    repeat with i from (lastPref + 1) to (count of argv) by 3
      set op to item i of argv
      set arg1 to item (i + 1) of argv
      set arg2 to item (i + 2) of argv
      if (id of active window as text) is not expectedWindow then error number -128
      if op is "paragraph-after" then
        set here to paragraph 1 of (create range d start p end p)
        set p to (end of content of text object of here) - 1
        set content of (create range d start p end p) to return
        set p to p + 1
      else if op is "paragraph-before" then
        set here to paragraph 1 of (create range d start p end p)
        set p to start of content of text object of here
        set content of (create range d start p end p) to arg1 & return
        set here to paragraph 1 of (create range d start p end p)
        set style of here to my builtinStyle(arg2)
        set p to end of content of text object of here
      else if op is "set-style" then
        set style of paragraph 1 of (create range d start p end p) to my builtinStyle(arg1)
      else if op is "insert-text" then
        set gapText to arg1
      else if op is "insert-field" then
        set suffixGap to ""
        if i + 3 ≤ (count of argv) and item (i + 3) of argv is "insert-text" then set suffixGap to item (i + 4) of argv
        -- In a note, Word counts an empty field and the next result
        -- as one character. Put their separator at the known edge first.
        if suffixGap is not "" and storyID is not "" then
          set body to text object of (my noteOf(d, character 1 of storyID, text 2 thru -1 of storyID))
          set k to my noteOffset(body, p)
          if k is 0 then
            if (start of content of body) is not p then error number -128
            insert text suffixGap at before character 1 of body
          else
            if (end of content of character k of body) is not p then error number -128
            insert text suffixGap at after character k of body
          end if
        end if
        if includeOutline is "p" then
          if not my isSame(my locationData(probe), opening) then error number -128
        end if
        set placed to my insertField(d, p, storyID, arg1, arg2, gapText, readyText)
        if arg2 is "1" then my leaveNote(d, p)
        if suffixGap is not "" and storyID is "" then
          set f to field ((text 2 thru -1 of placed) as integer) of d
          if not my isSame(content of field code of f, arg1) then error number -2700
          set q to (end of content of result range of f) + 1
          set content of (create range d start q end q) to suffixGap
        end if
        if lastPref > 9 then my writePreferences(d, items 10 thru lastPref of argv)
        return placed
      end if
    end repeat
    error number -1728
  end tell
end run

on builtinStyle(styleId)
  tell application "Microsoft Word"
    set builtins to {style normal, style heading1, style heading2, style heading3, style heading4, style heading5, style heading6, style heading7, style heading8, style heading9}
    return item (-(styleId as integer)) of builtins
  end tell
end builtinStyle"#;

    // Word leaves the cursor before the mark of a new note, and words typed on would go before it.
    // Only a cursor that still is where the citation went in goes behind it.
    const LEAVE_NOTE: &str = r#"
on leaveNote(d, p)
  try
    tell application "Microsoft Word"
      if (name of active document) is not (name of d) or (story type of selection) is not main text story then return
      if (selection start of selection) is not p or (selection end of selection) is not p then return
      select (create range d start (p + 1) end (p + 1))
    end tell
  end try
end leaveNote"#;

    // A detached, collapsed range stays in its own story. Do not select it:
    // the person can be typing elsewhere throughout a refresh.
    const INSERT_FIELD: &str = r#"
on insertField(d, p, storyID, code, inNote, gapText, shown)
  global madeNote, madeField, madeAt
  set madeNote to missing value
  set madeField to missing value
  set madeAt to p
  try
    return my putField(d, p, storyID, code, inNote, gapText, shown)
  on error why number failureNumber
    if failureNumber is not -1712 then
      try
        my withdrawField(d, p, code, shown)
      end try
    end if
    error why number failureNumber
  end try
end insertField

-- Only the objects just returned by make, still at the insertion point.
on withdrawField(d, pointInText, code, shown)
  global madeNote, madeField, madeAt
  tell application "Microsoft Word"
    if (name of active document) is not (name of d) then return
    set shownNow to ""
    if madeField is not missing value then
      if (start of content of field code of madeField) is not (madeAt + 1) then return
      set shownNow to my shownText(content of result range of madeField)
      if field type of madeField is not field auto text list then
        if not my isSame(content of field code of madeField, code) then return
        if shownNow is not "" and not my isSame(shownNow, shown) then return
      end if
    end if
    if madeNote is not missing value then
      if (start of content of note reference of madeNote) is not pointInText then return
      if not my freeNote(madeNote) then return
      set body to text object of madeNote
      set expectedCount to 0
      if madeField is not missing value then set expectedCount to 1
      if (count of fields of body) is not expectedCount then return
      if not my justCitation(my shownText(content of body), shownNow) then return
      delete madeNote
      set madeNote to missing value
    else if madeField is not missing value then
      if not my plainRange(field code of madeField) or not my plainRange(result range of madeField) then return
      if shownNow is not "" and not my isSame(shownNow, shown) then return
      delete madeField
    end if
  end tell
end withdrawField

on putField(d, p, storyID, code, inNote, gapText, shown)
  global madeNote, madeField, madeAt
  tell application "Microsoft Word"
    if storyID is "" then
      set spot to create range d start p end p
      if (start of content of spot) is not p or (end of content of spot) is not p then error number -128
    end if
    if inNote is "1" then
      -- "at spot" alone inserts at the active selection instead.
      set newNote to make new footnote at d with properties {text range:spot}
      set madeNote to newNote
      if (start of content of note reference of newNote) is not p then error number -2700
      set storyID to "n" & (entry_index of newNote)
      set body to text object of newNote
      if (content of body) is "No Reference" then set content of body to ""
      set p to start of content of body
      -- Place the field after Word's automatic space. Deleting the field
      -- then leaves exactly the original prefix before any added words.
      set prefixText to my shownText(content of body)
      if prefixText is " " or prefixText is ((string id 2) & " ") then set p to end of content of body
    end if
    set initialText to shown
    -- A list separator, quotes and switches can be field syntax.
    -- Put those citations directly in the result as literal text.
    if shown contains ";" or shown contains quote or shown contains "“" or shown contains "”" or shown contains "„" or shown contains "‟" or shown contains "«" or shown contains "»" or shown contains "\\" or shown contains return or shown contains linefeed or shown contains tab then set initialText to ""
    set instruction to ""
    if initialText is not "" then set instruction to quote & initialText & quote
    set madeAt to p
    -- Word creates ADDIN without a result separator. AutoTextList
    -- supplies one, so the result stays inside the field.
    if storyID is "" then
      set madeField to make new field at spot with properties {field type:field auto text list, field text:instruction}
    else
      set body to text object of (my noteOf(d, character 1 of storyID, text 2 thru -1 of storyID))
      set offsetInNote to my noteOffset(body, p)
      if offsetInNote is 0 then
        if p is not (start of content of body) then error number -128
        set madeField to make new field at beginning of body with properties {field type:field auto text list, field text:instruction}
      else
        if p is not (end of content of character offsetInNote of body) then error number -128
        set madeField to make new field at after character offsetInNote of body with properties {field type:field auto text list, field text:instruction}
      end if
    end if
    if storyID is "" then
      set lo to p - 1
      if lo < 0 then set lo to 0
      set fieldZone to create range d start lo end (p + 2)
    else
      set fieldZone to text object of (my noteOf(d, character 1 of storyID, text 2 thru -1 of storyID))
    end if
    repeat with k from 1 to (count of fields of fieldZone)
      if (start of content of field code of field k of fieldZone) is (p + 1) then
        if storyID is not "" then
          set placed to storyID & "." & k
          set f to field k of fieldZone
        else
          set i to entry_index of (field k of fieldZone)
          set f to field i of d
          set placed to "b" & i
        end if
        if (start of content of field code of f) is not (p + 1) or field type of f is not field auto text list then error number -2700
        if not my isSame(my shownText(content of result range of f), initialText) then error number -2700
        if (name of active document) is not (name of d) or (start of content of field code of f) is not (p + 1) then error number -2700
        set content of field code of f to code
        if not my isSame(content of field code of f, code) then error number -2700
        if initialText is "" and shown is not "" then
          if my shownText(content of result range of f) is not "" then error number -2700
          if (start of content of field code of f) is not (p + 1) or not my isSame(content of field code of f, code) then error number -2700
          set content of result range of f to shown
        end if
        if not my isSame(my shownText(content of result range of f), shown) then error number -2700
        if gapText is not "" then
          if (start of content of field code of f) is not (p + 1) then error number -2700
          if storyID is "" then
            set content of (create range d start p end p) to gapText
          else if offsetInNote > 0 then
            insert text gapText at after character offsetInNote of body
          end if
        end if
        return placed
      end if
    end repeat
    error number -1728
  end tell
end putField"#;

    // A hidden _Ref bookmark can be the only thing targeting a note mark.
    // Include hidden bookmarks for the check, then restore the setting.
    // Refuse the move if Word cannot confirm the setting.
    const BOOKMARKS: &str = r#"
on noBookmarks(r)
  -- A one-character note reference can have an enclosing bookmark ID
  -- even when Word reports zero bookmarks on the range.
  if (my enclosingBookmark(r)) is not 0 then return false
  set wasShowing to my includeHidden(r, missing value)
  if wasShowing is true then return (my bookmarkCount(r)) is 0
  if wasShowing is not false then return false
  try
    set isClear to (my includeHidden(r, true)) is true and (my bookmarkCount(r)) is 0
  on error message number code
    my restoreHidden(r)
    error message number code
  end try
  my restoreHidden(r)
  return isClear
end noBookmarks

on restoreHidden(r)
  repeat 2 times
    try
      if (my includeHidden(r, false)) is false then return
    end try
  end repeat
  error number -2700
end restoreHidden"#;

    /// The document a change was planned for, still in front and editable.
    const EDITABLE: &str = r#"
on editableDocument(argv)
  set {docName, expectedPath, expectedWindow} to items 1 thru 3 of argv
  tell application "Microsoft Word"
    if (count of documents) is 0 then error number -600
    set d to active document
    if name of d is not docName or (id of active window as text) is not expectedWindow then error number -128
    my checkBoundDocument(d, expectedPath)
    if read only of d or protection type of d is not no document protection then error number 9002
    return document docName
  end tell
end editableDocument"#;

    const MOVE_HELPERS: &str = r#"
on noteOf(d, kind, j)
  tell application "Microsoft Word"
    if kind is "n" then return footnote (j as integer) of d
    return endnote (j as integer) of d
  end tell
end noteOf

-- Word's set range loses the note story. Character references retain it,
-- and Word counts visible characters here, excluding field instructions.
on noteOffset(body, p)
  tell application "Microsoft Word"
    set lo to 0
    set hi to count of characters of body
    repeat while lo < hi
      set midIndex to (lo + hi + 1) div 2
      if (end of content of character midIndex of body) ≤ p then
        set lo to midIndex
      else
        set hi to midIndex - 1
      end if
    end repeat
    return lo
  end tell
end noteOffset

-- Notes can read alike, as each "Ibid." does, but no two hold the same codes.
on noteState(holder)
  tell application "Microsoft Word"
    set body to text object of holder
    set out to my shownText(content of body)
    repeat with k from 1 to (count of fields of body)
      set out to out & linefeed & (content of field code of field k of body)
    end repeat
    return out
  end tell
end noteState"#;

    const BOOKMARK_ACCESS: &str = r#"
on includeHidden(r, wanted)
  tell application "Microsoft Word"
    if wanted is not missing value then set show hidden bookmarks of r to wanted
    return show hidden bookmarks of r
  end tell
end includeHidden

on enclosingBookmark(r)
  tell application "Microsoft Word" to return bookmark id of r
end enclosingBookmark

on bookmarkCount(r)
  tell application "Microsoft Word" to return count of bookmarks of r
end bookmarkCount"#;

    const PLAIN_RANGES: &str = r#"
on plainRange(r)
  tell application "Microsoft Word"
    return my noBookmarks(r) and (my revisionCount(r)) is 0 and (my hasComment(r)) is false
  end tell
end plainRange

on freeNote(holder)
  tell application "Microsoft Word"
    set body to text object of holder
    return my plainRange(note reference of holder) and my plainRange(body) and (count of inline shapes of body) is 0 and (count of tables of body) is 0
  end tell
end freeNote

on fieldState(f)
  tell application "Microsoft Word"
    return (content of field code of f) & linefeed & (my shownText(content of result range of f))
  end tell
end fieldState

on plainField(d, f)
  tell application "Microsoft Word"
    set r to create range d start ((start of content of field code of f) - 1) end ((end of content of result range of f) + 1)
    return my plainRange(r) and (count of inline shapes of r) is 0
  end tell
end plainField"#;

    // Word exposes tracked changes, not an edit generation. Check the
    // complete main story and the actual ranges, including hidden anchors.
    const STYLE_GUARDS: &str = r#"
on styleDocument(argv)
  my editableDocument(argv)
  tell application "Microsoft Word"
    -- Keep subsequent field references bound to this document, even if
    -- another window comes forward between two Apple events.
    set d to document (item 1 of argv)
    if item 2 of argv is "" then error number -128
    my checkBoundDocument(d, item 2 of argv)
    -- Word can return missing value for window ID. The picker checks the
    -- original accessibility window at the click. Require exactly one view
    -- of this saved file and check the active view again for every write.
    if (count of windows of d) is not 1 then error number -128
    my checkBoundDocument(document of active window, item 2 of argv)
    if (track revisions of d) is not false then error number -128
    if (read only of d) is not false or (protection type of d) is not no document protection then error number 9002
    return d
  end tell
end styleDocument

on guardStory(argv, fieldTotal)
  set d to my styleDocument(argv)
  tell application "Microsoft Word"
    if (count of footnotes of d) is not 0 or (count of endnotes of d) is not 0 then error number -128
    if (count of fields of d) is not fieldTotal then error number -128
    if (my revisionCount(text object of d)) is not 0 then error number -128
  end tell
  return d
end guardStory

on guardField(argv, fieldNo)
  set d to my styleDocument(argv)
  tell application "Microsoft Word"
    set f to field fieldNo of d
    if (locked of f) is not false then error number -128
    set r to create range d start ((start of content of field code of f) - 1) end ((end of content of result range of f) + 1)
    if (my noBookmarks(r)) is not true or (my revisionCount(r)) is not 0 then error number -128
    if my hasComment(r) or (count of inline shapes of r) is not 0 then error number -128
    if (count of fields of r) is not 1 or (count of hyperlink objects of r) is not 0 then error number -128
    if (count of fields of result range of f) is not 0 or (count of fields of field code of f) is not 0 then error number -128
    -- A mixed or unreadable attribute cannot establish a plain result.
    set p to properties of font object of result range of f
    -- Word reports mixed faces as an empty name and mixed sizes or
    -- colours as missing values. Replacing the result would flatten them.
    if (class of (name of p)) is not text or (name of p) is "" then error number -128
    if (class of (font size of p)) is not real or (font size of p) is less than or equal to 0 then error number -128
    -- In the properties record Word calls automatic font colour “no highlight”.
    if (color index of p) is not no highlight then error number -128
    if (underline of p) is not underline none or (highlight color index of result range of f) is not no highlight then error number -128
    set styleFlags to {italic of p, bold of p, small caps of p, superscript of p, subscript of p, hidden of p, strike through of p, double strike through of p, all caps of p}
    repeat with markValue in styleFlags
      set flagValue to contents of markValue
      if (class of flagValue) is not boolean or flagValue is not false then error number -128
    end repeat
    return f
  end tell
end guardField"#;

    const STYLE_CHECKS: &str = r#"
on checkedField(argv, fieldNo, expectedCode, expectedText)
  set f to my guardField(argv, fieldNo)
  tell application "Microsoft Word"
    set liveCode to content of field code of f
    set liveText to content of result range of f
  end tell
  considering case, diacriticals, hyphens, punctuation and white space
    if liveCode is not expectedCode or liveText is not expectedText then error number -128
  end considering
  return f
end checkedField

on currentPreferences(d)
  -- Word keeps empty trailing properties. Count the nonempty pieces and
  -- read them by number, never in the order Word returns its properties.
  tell application "Microsoft Word"
    set pieceCount to 0
    repeat with k from 1 to (count of custom document properties of d)
      set p to custom document property k of d
      if name of p starts with "ZOTERO_PREF_" and value of p is not "" then set pieceCount to pieceCount + 1
    end repeat
    set nowPrefs to ""
    repeat with k from 1 to pieceCount
      set partName to "ZOTERO_PREF_" & k
      set partValue to value of custom document property partName of d
      if (class of partValue) is not text or partValue is "" then error number -128
      set nowPrefs to nowPrefs & partValue
    end repeat
  end tell
  return nowPrefs
end currentPreferences

on checkedStory(argv, fieldTotal, expectedPrefs)
  set d to my guardStory(argv, fieldTotal)
  set nowPrefs to my currentPreferences(d)
  considering case, diacriticals, hyphens, punctuation and white space
    if nowPrefs is not expectedPrefs then error number -128
  end considering
  return d
end checkedStory"#;

    // One batch for any number of fields. Only their addresses and data
    // travel as arguments. Word compiles the same script for a thousand as for one.
    const BATCH: &str = r#"
on applyFields(argv)
  set prefEnd to 4 + (item 4 of argv as integer)
  set expectedPrefs to item (prefEnd + 1) of argv
  set fieldTotal to item (prefEnd + 2) of argv as integer
  set d to my editableDocument(argv)
  set checkCaret to (count of argv) > (prefEnd + 2 + fieldTotal * 13)
  if checkCaret then my checkOpening(argv)
  if fieldTotal > 1 or checkCaret or expectedPrefs is not "" then
    repeat with k from 1 to fieldTotal
      set dataAt to prefEnd + 3 + (k - 1) * 13
      my verifyField(argv, d, k, items dataAt thru (dataAt + 12) of argv)
    end repeat
  end if
  my verifyStory(argv, d, fieldTotal, expectedPrefs)
  set beganWriting to false
  try
    repeat with k from 1 to fieldTotal
      set dataAt to prefEnd + 3 + (k - 1) * 13
      set parts to items dataAt thru (dataAt + 12) of argv
      set f to my verifyField(argv, d, k, parts)
      set beganWriting to true
      my writeField(argv, d, f, k, parts)
    end repeat
    my verifyStory(argv, d, fieldTotal, expectedPrefs)
    if prefEnd > 4 then my writePreferences(d, items 5 thru prefEnd of argv)
  on error number failureNumber
    if beganWriting then error number 9003
    error number failureNumber
  end try
end applyFields"#;

    // No selection, deletion or formatting operations are available to a
    // return offered for plain citations in a specific window.
    const PLAIN_FIELDS: &str = r#"
on verifyField(argv, d, k, parts)
  return my checkedField(argv, k, item 4 of parts, item 5 of parts)
end verifyField

on verifyStory(argv, d, fieldTotal, expectedPrefs)
  my checkedStory(argv, fieldTotal, expectedPrefs)
end verifyStory

on writeField(argv, d, f, k, parts)
  my writeCode(f, item 6 of parts)
  set f to my checkedField(argv, k, item 6 of parts, item 5 of parts)
  my writeResult(f, item 7 of parts)
end writeField"#;

    const PLAIN_WRITES: &str = r#"
on writeResult(f, newText)
  tell application "Microsoft Word" to set content of result range of f to newText
end writeResult

on writeCode(f, newCode)
  tell application "Microsoft Word" to set content of field code of f to newCode
end writeCode"#;

    fn fields_script(plain: bool, opening: bool) -> Result<String, Problem> {
        let mut source = format!("{BOUND_DOCUMENT}{EDITABLE}{REVISION_COUNT}{WRITE_PREFS}{BATCH}");
        if plain {
            source.push_str(&format!(
                "{BOOKMARKS}{BOOKMARK_ACCESS}{STYLE_GUARDS}{STYLE_CHECKS}{PLAIN_FIELDS}{PLAIN_WRITES}"
            ));
        } else {
            source.push_str(&format!(
                "{PLAIN}{TRACKED_AS}{BOOKMARKS}{BOOKMARK_ACCESS}{PLAIN_RANGES}{NOTE_BODY}{FIELDS}{}",
                font_handler()?
            ));
        }
        if opening {
            source.push_str(MOVE_HELPERS);
            source.push_str(PLACEMENT);
            source.push_str(
                r#"
on checkOpening(argv)
  set here to my locationData({item 1 of argv, item 2 of argv, item 3 of argv, "0"})
  if not my isSame(here, last item of argv) then error number -128
end checkOpening"#,
            );
        }
        source.push_str(WRITE_INPUT);
        source.push_str("\n  my applyFields(argv)\n  return \"\"\nend run");
        Ok(source)
    }

    impl ibis_engine::word::StyleDocument for Word {
        fn bind_style_window(&mut self, path: &Path) -> Result<(), Problem> {
            if !path.is_absolute() || self.bound.as_ref().is_none_or(|bound| bound.window.is_empty()) {
                return Err(Problem::Switched);
            }
            self.expected_path = path.to_str().ok_or(Problem::Switched)?.to_owned();
            self.check_foreground()
        }

        fn guard_style_ranges(&mut self, snapshot: &Snapshot, writing: bool) -> Result<(), Problem> {
            self.check_foreground()?;
            let count = snapshot.fields.len();
            let source = format!(
                r#"{BOUND_DOCUMENT}{EDITABLE}{BOOKMARKS}{BOOKMARK_ACCESS}{REVISION_COUNT}{STYLE_GUARDS}{STYLE_CHECKS}
on run argv
  set d to my guardStory(argv, {count})
  repeat with i from 1 to {count}
    my guardField(argv, i)
  end repeat
  return my currentPreferences(d)
end run"#
            );
            let prefs = self.on_document(time_for(count), &source, &[], ScriptKind::Read)?;
            if snapshot.prefs.as_ref() != Some(&prefs) {
                return Err(Problem::Changed);
            }
            if writing {
                self.plain_prefs = Some(prefs);
            }
            Ok(())
        }
    }

    // Each place is a kind, a number and its fields: `b`, a field of the text
    // and nothing, or a note and the fields that would leave it.
    const PLACES: &str = r#"
on run argv
  set d to my editableDocument(argv)
  set {unitSep, recordSep} to items 4 thru 5 of argv
  set out to ""
  repeat with i from 6 to (count of argv) by 3
    -- `kind` belongs to AppleScript's own file information: it can't be set here.
    set {noteKind, n, leaving} to items i thru (i + 2) of argv
    set noteFacts to ""
    tell application "Microsoft Word"
      if noteKind is "b" then
        set f to field (n as integer) of d
        set p to (start of content of field code of f) - 1
        set canMove to my plainField(d, f)
        set noteFacts to unitSep & (my fieldState(f))
      else
        set holder to my noteOf(d, noteKind, n)
        set p to start of content of note reference of holder
        set canMove to my freeNote(holder)
        set body to text object of holder
        set noteFacts to unitSep & (count of fields of body) & unitSep & ((count of inline shapes of body) + (count of tables of body)) & unitSep & (my shownText(content of body)) & unitSep & (my noteState(holder))
        set AppleScript's text item delimiters to ","
        set leavingFields to text items of leaving
        repeat with k in leavingFields
          set noteFacts to noteFacts & unitSep & (my shownText(content of result range of field (k as integer) of body))
        end repeat
      end if
      if p > 0 then set canMove to canMove and my plainRange(create range d start (p - 1) end p)
      if not canMove then set noteFacts to unitSep
      set here to start of content of text object of paragraph 1 of (create range d start p end p)
      set out to out & (my shownText(content of (create range d start here end p))) & unitSep & (count of footnotes of (create range d start 0 end p)) & noteFacts & recordSep
    end tell
  end repeat
  return out
end run"#;

    // `to-note`, a field of the text and the text to take away before it, or
    // `to-text`, a note, its state when measured, how many citations leave
    // it, and each one's text before and field number.
    const CONVERT: &str = r#"
on run argv
  set d to my editableDocument(argv)
  set i to 4
  try
    repeat while i <= (count of argv)
      set d to my editableDocument(argv)
      if item i of argv is "to-note" then
        my moveToNote(d, item (i + 1) of argv as integer, item (i + 2) of argv, item (i + 3) of argv)
        set i to i + 4
      else
        set {noteKind, j, said, total} to items (i + 1) thru (i + 4) of argv
        set lastItem to i + 4 + 2 * (total as integer)
        my moveToText(d, noteKind, j, said, items (i + 5) thru lastItem of argv)
        set i to lastItem + 1
      end if
    end repeat
  on error message number code
    -- Only the first step can still refuse: after it, a part has moved.
    if code is -128 and i > 4 then set code to -2700
    error message number code
  end try
  return ""
end run

on moveToNote(d, n, gapText, said)
  global madeNote
  set madeNote to missing value
  tell application "Microsoft Word"
    set f to field n of d
    my checkUnchanged(my fieldState(f), said)
    if not my plainField(d, f) then error number -128
    set code to content of field code of f
    set shown to my shownText(content of result range of f)
    set q to (end of content of result range of f) + 1
    my checkUnchanged(my fieldState(f), said)
    if (end of content of result range of f) + 1 is not q then error number -128
    try
      my insertField(d, q, "", code, "1", "", shown)
      set holder to madeNote
      set f to field n of d
      my checkCopy(my fieldState(f), said)
      if not my plainField(d, f) then error number -2700
      if (start of content of note reference of holder) is not ((end of content of result range of f) + 1) then error number -2700
      if not my freeNote(holder) or (count of fields of text object of holder) is not 1 then error number -2700
      my checkCopy(my fieldState(field 1 of text object of holder), said)
      set {nowState, lo, hi, actualGap, isPlain} to my readCopy(d, n, length of gapText)
      if not isPlain or hi is not (start of content of note reference of holder) then error number -2700
      my checkCopy(nowState, said)
      my checkCopy(actualGap, gapText)
      -- Remove the space and the field together.
      set originalRange to create range d start lo end hi
      my checkCopy(my fieldState(field 1 of originalRange), said)
      my checkCopy(my shownText(content of originalRange), gapText & shown)
      set content of originalRange to ""
    on error why number failureNumber
      -- A refusal after copying can leave the same citation in two stories.
      -- Withdraw only an untouched copy, while the original still stands.
      if failureNumber is not -1712 and madeNote is not missing value then
        try
          set holder to madeNote
          set body to text object of holder
          if (count of fields of body) is 0 and my freeNote(holder) then
            my checkCopy(my fieldState(field n of d), said)
            if (start of content of note reference of holder) is q and my justCitation(my shownText(content of body), "") then delete holder
          else if (count of fields of body) is 1 and my freeNote(holder) then
            set copyField to field 1 of body
            my checkCopy(content of field code of copyField, code)
            set copyText to my shownText(content of result range of copyField)
            if copyText is not "" then my checkCopy(copyText, shown)
            set noteText to my shownText(content of body)
            if my justCitation(noteText, copyText) then
              my checkCopy(my fieldState(field n of d), said)
              if (start of content of note reference of holder) is q then delete holder
            end if
          end if
        end try
      end if
      error why number failureNumber
    end try
  end tell
end moveToNote

on readCopy(d, fieldNumber, gapSize)
  tell application "Microsoft Word"
    set f to field fieldNumber of d
    set p to (start of content of field code of f) - 1
    set q to (end of content of result range of f) + 1
    set lo to p - gapSize
    set gapText to ""
    if gapSize > 0 then set gapText to content of (create range d start lo end p)
    return {my fieldState(f), lo, q, gapText, my plainRange(create range d start lo end q)}
  end tell
end readCopy

on moveToText(d, kind, j, said, citations)
  set placedFields to {}
  tell application "Microsoft Word"
    set holder to my noteOf(d, kind, j)
    my checkUnchanged(my noteState(holder), said)
    if not my freeNote(holder) then error number -128
    try
      repeat with i from 1 to (count of citations) by 2
        set gapText to item i of citations
        set n to (item (i + 1) of citations) as integer
        set code to content of field code of field n of text object of holder
        set shown to my shownText(content of result range of field n of text object of holder)
        -- The mark moves on with each citation put in front of it.
        my checkCopy(my noteState(holder), said)
        set p to start of content of note reference of holder
        set placed to my insertField(d, p, "", code, "0", gapText, shown)
        set fieldNumber to (text 2 thru -1 of placed) as integer
        set end of placedFields to {fieldNumber, code & linefeed & shown, gapText}
        set holder to my noteOf(d, kind, j)
      end repeat
      my checkCopies(d, placedFields, start of content of note reference of holder)
      if not my freeNote(holder) then error number -2700
      -- Words added to the note meanwhile stay, and the person hears of it.
      my checkCopy(my noteState(holder), said)
      delete holder
    on error why number failureNumber
      if failureNumber is not -1712 and placedFields is not {} then
        try
          my checkCopy(my noteState(holder), said)
          set hi to start of content of note reference of holder
          set lo to my checkCopies(d, placedFields, hi)
          set copiedRange to create range d start lo end hi
          if (count of fields of copiedRange) is (count of placedFields) then
            my checkCopy(my noteState(holder), said)
            if (start of content of note reference of holder) is hi then set content of copiedRange to ""
          end if
        end try
      end if
      error why number failureNumber
    end try
  end tell
end moveToText"#;

    const CHECK_COPIES: &str = r#"
on checkCopy(nowText, said)
  try
    my checkUnchanged(nowText, said)
  on error
    error number -2700
  end try
end checkCopy

on checkUnchanged(nowText, said)
  considering case, diacriticals, hyphens, punctuation and white space
    if nowText is not said then error number -128
  end considering
end checkUnchanged

-- Work back from the live mark. A later insertion can change an earlier copy.
on checkCopies(d, placedFields, boundary)
  repeat with placedInfo in reverse of placedFields
    set {fieldNumber, expectedState, gapText} to contents of placedInfo
    set {nowState, lo, hi, actualGap, isPlain} to my readCopy(d, fieldNumber, length of gapText)
    if not isPlain or hi is not boundary then error number -2700
    my checkCopy(nowState, expectedState)
    my checkCopy(actualGap, gapText)
    set boundary to lo
  end repeat
  return boundary
end checkCopies"#;

    fn font_handler() -> Result<String, Problem> {
        use std::fmt::Write as _;

        let mut source = String::from(
            r#"
on resetFont(r)
  tell application "Microsoft Word"
    set p to missing value
    try
      set p to properties of font object of r
    end try
"#,
        );
        // Each write adds an Undo step. Skip it only for a known match.
        for (property, target) in [
            ("italic", "false"),
            ("bold", "false"),
            ("small caps", "false"),
            ("underline", "underline none"),
            ("superscript", "false"),
            ("subscript", "false"),
        ] {
            writeln!(
                source,
                r#"    set needsChange to true
    if p is not missing value then
      try
        set v to {property} of p
        if v is not missing value then set needsChange to (v is not {target})
      end try
    end if
    if needsChange then set {property} of font object of r to {target}"#
            )
            .map_err(|_| Problem::Engine)?;
        }
        source.push_str("  end tell\nend resetFont");
        Ok(source)
    }

    // The note text object may start after the automatic reference mark.
    // An extra blank, a paragraph or even an invisible character belongs to the author.
    const NOTE_BODY: &str = r#"
on justCitation(bodyText, citationText)
  set marker to string id 2
  repeat with prefixText in {"", " ", marker, marker & " "}
    if (id of bodyText) is (id of ((contents of prefixText) & citationText)) then return true
  end repeat
  return false
end justCitation"#;

    const FIELDS: &str = r#"
on verifyStory(argv, d, fieldTotal, expectedPrefs)
  if fieldTotal > 1 then my editableDocument(argv)
end verifyStory

on verifyField(argv, d, k, parts)
  set {storyID, n, idx, expect, oldText} to items 1 thru 5 of parts
  tell application "Microsoft Word"
    try
      if name of active document is not name of d then error number -128
      if storyID is "b" then
        set f to field (n as integer) of d
      else if storyID is "n" then
        set f to field (idx as integer) of text object of footnote (n as integer) of d
      else if storyID is "e" then
        set f to field (idx as integer) of text object of endnote (n as integer) of d
      else
        error number -128
      end if
      set revisionState to my rangeState(f)
      if revisionState is "deleted" or (item 11 of parts is not "1" and revisionState is not "") then error number -128
      set nowCode to content of field code of f
      set nowText to my shownText(content of result range of f)
    on error number -1728
      error number -128
    end try
  end tell
  if not my isSame(nowCode, expect) or not my isSame(nowText, oldText) then error number -128
  return f
end verifyField

on writeHeading(d, f, oldHeading, newHeading)
  tell application "Microsoft Word"
    set p to (start of content of field code of f) - 1
    set p to start of content of text object of paragraph 1 of (create range d start p end p)
    if p is 0 then return
    set r to text object of paragraph 1 of (create range d start (p - 1) end (p - 1))
    if not my isSame(my shownText(content of r), oldHeading & return) then return
    if not my plainRange(r) or (count of fields of r) is not 0 then return
    if newHeading is "" then
      delete r
    else
      set content of (create range d start (start of content of r) end ((end of content of r) - 1)) to newHeading
    end if
  end tell
end writeHeading

on writeField(argv, d, f, k, parts)
  set {expect, oldText, code, txt, spans, leftIndent, firstLineIndent, codeOnly, oldHeading, newHeading} to items 4 thru 13 of parts
  -- What stands above the list moves neither the field nor its number.
  if oldHeading is not "" then my writeHeading(d, f, oldHeading, newHeading)
  tell application "Microsoft Word"
    if code is "" then
      if codeOnly is "note" then
        set d to my editableDocument(argv)
        set j to item 2 of parts as integer
        if item 1 of parts is "n" then
          set holder to footnote j of d
        else if item 1 of parts is "e" then
          set holder to endnote j of d
        else
          error number -128
        end if
        set body to text object of holder
        if (count of fields of body) is 1 and my freeNote(holder) then
          my verifyField(argv, d, k, parts)
          if my justCitation(my shownText(content of body), oldText) then
            delete holder
            return
          end if
        end if
        set f to my verifyField(argv, d, k, parts)
      end if
      delete f
      return
    end if
    if codeOnly is "1" then
      set content of field code of f to code
      return
    end if
    -- Undo takes back one of these at a time, the last first: once the old
    -- text shows again, its code must be back too.
    set content of result range of f to txt
    try
      if not my isSame(content of field code of f, expect) then error number 9003
      if not my isSame(my shownText(content of result range of f), txt) then error number 9003
      if not my isSame(expect, code) then set content of field code of f to code
    on error whyNot number whyNumber
      -- Only Ibis's own text goes back, never words typed meanwhile.
      if my isSame(content of field code of f, expect) and my isSame(content of result range of f, txt) then set content of result range of f to oldText
      error whyNot number whyNumber
    end try
    if not my isSame(content of field code of f, code) then error number 9003
    set r to result range of f
    if not my isSame(my shownText(content of r), txt) then error number 9003
    if spans is not "" then set base to start of content of r
    my resetFont(r)
    if leftIndent is not "" then
      set paragraph format left indent of paragraph format of r to (leftIndent as integer)
      set first line indent of paragraph format of r to (firstLineIndent as integer)
    end if
    set AppleScript's text item delimiters to ","
    set spanList to text items of spans
    set AppleScript's text item delimiters to ":"
    repeat with s in spanList
      if (length of s) > 0 then
        set {a, b, flags} to text items of (contents of s)
        set j to a as integer
        set stopAt to b as integer
        repeat while j < stopAt
          if story type of r is main text story then
            set segmentRange to create range d start (base + j) end (base + stopAt)
            set j to stopAt
          else
            -- A note range made with set range loses its story. Use whole
            -- words where they fit, including any trailing space Word counts.
            set segmentRange to character (j + 1) of r
            set part to word 1 of segmentRange
            set nextOffset to (end of content of part) - base
            if nextOffset > j and nextOffset ≤ stopAt and (start of content of part) is (base + j) then
              set segmentRange to part
              set j to nextOffset
            else
              set j to j + 1
            end if
          end if
          if flags contains "i" then set italic of font object of segmentRange to true
          if flags contains "b" then set bold of font object of segmentRange to true
          if flags contains "c" then set small caps of font object of segmentRange to true
          if flags contains "u" then set underline of font object of segmentRange to underline single
          if flags contains "p" then set superscript of font object of segmentRange to true
          if flags contains "s" then set subscript of font object of segmentRange to true
        end repeat
      end if
    end repeat
  end tell
end writeField"#;

    const WRITE_INPUT: &str = r#"
on run argv
  set argsFile to POSIX file (item 1 of argv)
  set body to read argsFile as «class utf8»
  set AppleScript's text item delimiters to string id 0
  set argv to text items of body
"#;

    fn write_args(args: &[String]) -> Result<tempfile::NamedTempFile, Problem> {
        // Larger bibliographies can exceed the system's argv limit.
        use std::io::Write as _;
        if args.iter().any(|arg| arg.contains('\0')) {
            return Err(Problem::Changed);
        }
        let mut input = tempfile::NamedTempFile::new().map_err(|_| Problem::Engine)?;
        input
            .write_all(args.join("\0").as_bytes())
            .map_err(|_| Problem::Engine)?;
        Ok(input)
    }

    fn edit_arguments(edit: &Edit) -> [String; 10] {
        let heading =
            |words: fn(&ibis_engine::HeadingEdit) -> &String| edit.source.heading.as_ref().map(words).cloned();
        let spans = edit
            .spans
            .iter()
            .map(|(start, end, flags)| format!("{start}:{end}:{flags}"))
            .collect::<Vec<_>>()
            .join(",");
        let flag = |on: bool| if on { "1" } else { "0" };
        [
            edit.expect.clone(),
            edit.old_text.clone(),
            edit.code.clone(),
            edit.text.clone(),
            spans,
            edit.indent
                .map_or_else(String::new, |indent| indent.left_points.to_string()),
            edit.indent
                .map_or_else(String::new, |indent| indent.first_line_points.to_string()),
            if edit.source.remove_note {
                "note"
            } else {
                flag(edit.code_only)
            }
            .into(),
            heading(|heading| &heading.was).unwrap_or_default(),
            heading(|heading| &heading.now).unwrap_or_default(),
        ]
    }

    impl Word {
        fn body_point(&self) -> Option<i64> {
            let selection = &self.selection.as_ref()?.0;
            if !self.story.is_empty() || selection.enclosing > 0 {
                return None;
            }
            if self.last.as_ref().is_some_and(read::Survey::body_only) {
                return self.preceding_fields;
            }
            Some(selection.end)
        }

        fn point(&self) -> Result<InsertionPoint, Problem> {
            let (selection, at) = self.selection.as_ref().ok_or(Problem::Selection)?;
            Ok(InsertionPoint {
                story: self.story.clone(),
                position: selection.end,
                before: at.preceding.clone(),
                enclosing: selection.enclosing,
                prior: self.preceding_fields.ok_or(Problem::Changed)?,
            })
        }

        fn pin(&mut self) -> Result<(), Problem> {
            let opened = self.point()?;
            if opened.enclosing != 0 {
                return Ok(());
            }
            let source = format!(
                "{PLAIN}{BOUND_DOCUMENT}{MOVE_HELPERS}{PLACEMENT}\non run argv\n  return my locationData(argv)\nend run"
            );
            let mut checked = opened.locate(self.left.as_ref(), |edge| {
                let reply = self.on_document(
                    SCRIPT_TIMEOUT,
                    &source,
                    &["0".into(), edge.story.clone(), edge.position.to_string()],
                    ScriptKind::Read,
                )?;
                let mut now = Self::front(None, None)?;
                now.remember(reply)?;
                Ok((now.point()?, now))
            })?;
            let (original, at) = self.selection.as_mut().ok_or(Problem::Selection)?;
            let (selection, fresh) = checked.selection.take().ok_or(Problem::Changed)?;
            if selection.end != opened.position {
                at.following.clear();
            }
            at.preceding = fresh.preceding;
            *original = selection;
            self.opening = checked.opening;
            self.pinned = true;
            Ok(())
        }

        fn put(&mut self, insert: WordInsertion, ready: &str, prefs: &[(String, String)]) -> Result<String, Problem> {
            self.check_foreground()?;
            let bibliography = matches!(&insert, WordInsertion::Bibliography { .. });
            let opening = self.opening.take().ok_or(Problem::Changed)?;
            let bound = self.bound.as_ref().ok_or(Problem::NoDocument)?;
            let (name, window) = (bound.name.as_str(), bound.window.as_str());
            let (selection, mut at) = self.selection.take().ok_or(Problem::Word(None))?;
            let point = selection
                .point(&mut at.preceding)
                .ok_or(Problem::Selection)?
                .to_string();
            let steps = placement(&at, insert)?;
            let arguments = steps
                .into_iter()
                .flat_map(|step| match step {
                    WordStep::ParagraphAfter => ["paragraph-after".into(), String::new(), String::new()],
                    WordStep::ParagraphBefore { text, style } => ["paragraph-before".into(), text, style.to_string()],
                    WordStep::SetStyle { id } => ["set-style".into(), id.to_string(), String::new()],
                    WordStep::InsertText { text } => ["insert-text".into(), text, String::new()],
                    WordStep::InsertField { code, footnote } => {
                        ["insert-field".into(), code, u8::from(footnote).to_string()]
                    }
                })
                .collect::<Vec<_>>();
            let mut args = vec![
                name.to_owned(),
                self.expected_path.clone(),
                window.to_owned(),
                if self.pinned {
                    "p".into()
                } else {
                    u8::from(bibliography).to_string()
                },
                opening,
                self.story.clone(),
                point,
                ready.into(),
                (prefs.len() * 2).to_string(),
            ];
            for (key, value) in prefs {
                args.extend([key.clone(), value.clone()]);
            }
            args.extend(arguments);
            let input = write_args(&args)?;
            osascript(
                &format!(
                    "{PLAIN}{BOUND_DOCUMENT}{EDITABLE}{MOVE_HELPERS}{PLACEMENT}{INSERT_FIELD}{LEAVE_NOTE}\
                     {BOOKMARKS}{BOOKMARK_ACCESS}{REVISION_COUNT}{PLAIN_RANGES}{NOTE_BODY}{WRITE_PREFS}{WRITE_INPUT}{INSERT}"
                ),
                &[input.path().to_str().ok_or(Problem::Engine)?],
                ScriptKind::Change,
            )
            .map_err(|problem| match problem {
                Problem::Word(_) => Problem::ChangeUnconfirmed,
                problem => problem,
            })
        }

        fn capture(&mut self, bibliography: bool) -> Result<(), Problem> {
            let bound = self.bound.as_ref().ok_or(Problem::NoDocument)?;
            let (name, window) = (bound.name.as_str(), bound.window.as_str());
            let flag = |on| if on { "1" } else { "0" };
            let reply = osascript(
                &format!(
                    "{PLAIN}{BOUND_DOCUMENT}{MOVE_HELPERS}{PLACEMENT}\non run argv\n  return my locationData(argv)\nend run"
                ),
                &[name, &self.expected_path, window, flag(bibliography)],
                ScriptKind::Read,
            )?;
            self.remember(reply)
        }

        fn remember(&mut self, reply: String) -> Result<(), Problem> {
            let mut at = WordPlacement {
                selection: WordSelection::Caret,
                paragraph: WordParagraph::default(),
                previous: None,
                next: None,
                outline: Vec::new(),
                preceding: String::new(),
                following: String::new(),
            };
            self.hit = None;
            self.preceding_fields = None;
            self.story_length = None;
            let mut left = None;
            let mut enclosing = None;
            let mut coordinates = None;
            let mut field = None;
            let position = |s: &str| s.parse::<i64>().map_err(|_| Problem::Word(None));
            for record in reply.split(moves::RECORD).filter(|record| !record.is_empty()) {
                let mut parts = record.splitn(4, moves::UNIT);
                match (parts.next(), parts.next(), parts.next(), parts.next()) {
                    (Some("L"), Some(text), None, None) => left = Some(text.to_owned()),
                    (Some("A"), Some(text), None, None) => at.following = text.into(),
                    (Some("O"), Some(n), None, None) => self.preceding_fields = Some(position(n)?),
                    (Some("I"), Some(id), None, None) => self.hit = Some(id.into()),
                    (Some("D"), Some(size), None, None) => self.story_length = Some(position(size)?),
                    (Some("T"), Some(story), None, None) => self.story = story.into(),
                    (Some("E"), Some(count), None, None) => {
                        enclosing = count.parse().ok();
                    }
                    (Some("S"), Some(start), Some(end), Some(text)) => {
                        coordinates = Some((position(start)?, position(end)?));
                        at.preceding = text.into();
                        if start != end {
                            at.selection = WordSelection::Range;
                        }
                    }
                    (Some("F"), Some(before), Some(first), Some(rest)) => {
                        let (after, through) = rest.split_once(moves::UNIT).ok_or(Problem::Word(None))?;
                        field = Some(Citation {
                            before: position(before)?,
                            first: position(first)?,
                            after: position(after)?,
                            through: through.into(),
                        });
                    }
                    (Some(kind), Some(level), Some(style), Some(text)) => {
                        let paragraph = WordParagraph {
                            text: text.into(),
                            style: style.into(),
                            outline_level: level.parse().ok(),
                        };
                        match kind {
                            "C" => at.paragraph = paragraph,
                            "P" => at.previous = Some(paragraph),
                            "N" => at.next = Some(paragraph),
                            "H" => at.outline.push(paragraph),
                            _ => return Err(Problem::Word(None)),
                        }
                    }
                    _ => return Err(Problem::Word(None)),
                }
            }
            let (start, end) = coordinates.ok_or(Problem::Word(None))?;
            let enclosing = enclosing.ok_or(Problem::Word(None))?;
            self.left = left.map(|before| InsertionPoint {
                story: self.story.clone(),
                position: start,
                before,
                enclosing,
                prior: self.preceding_fields.unwrap_or_default(),
            });
            self.opening = Some(reply);
            let mut selection = Selection {
                start,
                end,
                enclosing,
                field,
            };
            if self.offered {
                selection.outside_edge(&mut at.preceding);
                if selection.end > end {
                    self.preceding_fields = self.preceding_fields.map(|n| n + 1);
                }
                if selection.enclosing != 0 && selection.citation().is_none() {
                    return Err(Problem::Selection);
                }
            }
            self.selection = Some((selection, at));
            Ok(())
        }
    }

    impl Document for Word {
        fn host(&self) -> Option<ibis_engine::FieldsApp> {
            Some(ibis_engine::FieldsApp::Word)
        }
        fn read(&mut self) -> Result<Snapshot, Problem> {
            self.snapshot()
        }

        fn capture_placement(&mut self, bibliography: bool) -> Result<(), Problem> {
            if self.selection.is_none() {
                if self.offered {
                    return Err(Problem::Changed);
                }
                self.capture(bibliography)?;
            }
            Ok(())
        }

        fn selected_citation(&self, snapshot: &Snapshot) -> Result<Option<String>, Problem> {
            if !self.offered {
                return Ok(None);
            }
            let selection = &self.selection.as_ref().ok_or(Problem::Selection)?.0;
            let Some(before) = selection.citation() else {
                return Ok(None);
            };
            let field = snapshot.fields.iter().find(|f| {
                if self.story.is_empty() {
                    f.note == 0 && f.at == before + 1
                } else {
                    self.hit.as_ref() == Some(&f.id)
                }
            });
            field.map(|f| Some(f.id.clone())).ok_or(Problem::Changed)
        }

        fn project(&mut self, before: &Snapshot, mut insert: WordInsertion) -> Result<(Snapshot, String), Problem> {
            if self.offered && matches!(insert, WordInsertion::Citation { .. }) {
                self.pin()?;
            }
            let (selection, at) = self.selection.as_ref().ok_or(Problem::Selection)?;
            let point = selection
                .clone()
                .point(&mut at.preceding.clone())
                .ok_or(Problem::Selection)?;
            let note = if self.story.is_empty() {
                None
            } else {
                let anchor = self
                    .last
                    .as_ref()
                    .and_then(|s| s.anchor(&self.story))
                    .ok_or(Problem::Selection)?;
                Some((
                    self.story.as_str(),
                    anchor,
                    self.preceding_fields.ok_or(Problem::Selection)?,
                ))
            };
            headed(at, &mut insert)?;
            let next = before.project_insertion(
                &mut insert,
                self.body_point().unwrap_or(point),
                self.last.as_ref().map_or(0, |s| s.notes_before(point)),
                note,
            )?;
            self.pending = Some((before.clone(), insert));
            Ok(next)
        }

        fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
            if let Some((before, mut insert)) = self.pending.take() {
                let new = edits
                    .iter()
                    .find(|e| e.id == "pending" && !e.code_only && !e.text.is_empty())
                    .ok_or(Problem::Changed)?;
                match &mut insert {
                    WordInsertion::Citation { code, .. } | WordInsertion::Bibliography { code, .. } => {
                        code.clone_from(&new.code)
                    }
                }
                let one = edits.len() == 1 && new.spans.is_empty() && new.indent.is_none();
                if !self.confirm_insertion(&before)? {
                    before.check(&self.read()?)?;
                }
                let id = self.put(insert, &new.text, if one { prefs.unwrap_or_default() } else { &[] })?;
                if one {
                    return Ok(());
                }
                // A note or a field can renumber every following field.
                let now = self.read()?;
                let added = now
                    .fields
                    .iter()
                    .position(|f| f.id == id && f.shows(&new.code, &new.text) && !f.held)
                    .ok_or(Problem::ChangeUnconfirmed)?;
                let old = now.fields.iter().filter(|f| f.id != id);
                if now.name != before.name
                    || now.prefs != before.prefs
                    || now.fields.len() != before.fields.len() + 1
                    || old
                        .zip(&before.fields)
                        .any(|(a, b)| a.held != b.held || !a.shows(&b.code, &b.text))
                {
                    return Err(Problem::ChangeUnconfirmed);
                }
                let mut edits = edits.to_vec();
                for edit in &mut edits {
                    if edit.id == "pending" {
                        edit.id.clone_from(&id);
                        edit.code.clone_from(&now.fields[added].code);
                    } else {
                        let at = before
                            .fields
                            .iter()
                            .position(|f| f.id == edit.id)
                            .ok_or(Problem::Changed)?;
                        edit.id.clone_from(&now.fields[at + usize::from(at >= added)].id);
                    }
                    let live = now.fields.iter().find(|f| f.id == edit.id).ok_or(Problem::Changed)?;
                    edit.expect.clone_from(&live.code);
                    edit.old_text.clone_from(&live.text);
                }
                return self.write(prefs, &edits);
            }
            self.check_foreground()?;
            let bound = self.bound.as_ref().ok_or(Problem::NoDocument)?;
            let (name, window) = (bound.name.as_str(), bound.window.as_str());
            let pieces = prefs.unwrap_or_default();
            let mut args = vec![
                name.to_owned(),
                self.expected_path.clone(),
                window.to_owned(),
                (pieces.len() * 2).to_string(),
            ];
            for (key, value) in pieces {
                args.extend([key.clone(), value.clone()]);
            }
            let expected = self.plain_prefs.take();
            let plain = expected.is_some();
            if plain && (edits.is_empty() || pieces.is_empty() || self.opening.is_some()) {
                return Err(Problem::Changed);
            }
            args.extend([expected.unwrap_or_default(), edits.len().to_string()]);
            for (index, edit) in edits.iter().enumerate() {
                if plain && !edit.plain_citation(index) || !edit.id.starts_with(['b', 'n', 'e']) {
                    return Err(Problem::Changed);
                }
                let place = moves::asked(std::slice::from_ref(&edit.id));
                if place[1].parse::<u32>().is_err()
                    || (place[0] == "b" && !place[2].is_empty())
                    || (place[0] != "b" && place[2].parse::<u32>().is_err())
                {
                    return Err(Problem::Changed);
                }
                args.extend(place);
                args.extend(edit_arguments(edit));
            }
            let source = fields_script(plain, self.opening.is_some())?;
            args.extend(self.opening.take());
            let input = write_args(&args)?;
            let path = input.path().to_str().ok_or(Problem::Engine)?;
            let time = time_for(edits.iter().map(|edit| 1 + edit.spans.len()).sum());
            let write = || osascript_within(time, &source, &[path], ScriptKind::Change).map(drop);
            if plain { write() } else { self.untracked(|_| write()) }
        }

        fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem> {
            self.check_foreground()?;
            self.moving.clear();
            for ids in moves::by_place(notes, ids).chunks(moves::AT_ONCE) {
                let mut args = vec![moves::UNIT.to_owned(), moves::RECORD.to_owned()];
                args.extend(ids.iter().flat_map(|ids| moves::asked(ids)));
                let reply = self.on_document(
                    SCRIPT_TIMEOUT,
                    &format!("{PLAIN}{BOUND_DOCUMENT}{BOOKMARKS}{EDITABLE}{REVISION_COUNT}{MOVE_HELPERS}{BOOKMARK_ACCESS}{PLAIN_RANGES}{PLACES}"),
                    &args,
                    ScriptKind::Read,
                )?;
                self.moving
                    .extend(moves::measured(ids, &reply).ok_or(Problem::Changed)?);
            }
            self.moving.retain(|(_, state)| !state.is_empty());
            Ok(self.moving.iter().map(|(place, _)| place.clone()).collect())
        }

        fn check_places(&self, snapshot: &Snapshot) -> Result<(), Problem> {
            for (place, state) in &self.moving {
                let field = |id: &str| snapshot.fields.iter().find(|f| f.id == id).ok_or(Problem::Changed);
                if let [id] = &place.ids[..]
                    && id.starts_with('b')
                {
                    let f = field(id)?;
                    if *state != format!("{}\n{}", f.code, f.text) {
                        return Err(Problem::Changed);
                    }
                } else if place.outside.is_some() {
                    // noteState ends in every field code, in order. A note
                    // containing any other fields cannot move as a unit.
                    let mut rest = state.as_str();
                    for id in place.ids.iter().rev() {
                        rest = rest
                            .strip_suffix(&field(id)?.code)
                            .and_then(|s| s.strip_suffix('\n'))
                            .ok_or(Problem::Changed)?;
                    }
                }
            }
            Ok(())
        }

        fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem> {
            // Apple Events are slow, so a long document goes in parts. The last
            // places move first, so the rest keep their numbers.
            self.untracked(|word| {
                for (part, steps) in steps.chunks(moves::AT_ONCE).enumerate() {
                    let moved = word.check_foreground().and_then(|()| {
                        let args = moves::arguments(steps, &word.moving).ok_or(Problem::Changed)?;
                        let citations = steps.iter().map(|step| match step {
                            MoveStep::ToNote { .. } => 1,
                            MoveStep::ToText { citations } => citations.len(),
                        });
                        word.on_document(
                            time_for(citations.sum()),
                            &format!(
                                "{PLAIN}{BOUND_DOCUMENT}{BOOKMARKS}{EDITABLE}{REVISION_COUNT}{MOVE_HELPERS}{BOOKMARK_ACCESS}{PLAIN_RANGES}\
                                 {CONVERT}{CHECK_COPIES}{NOTE_BODY}{INSERT_FIELD}"
                            ),
                            &args,
                            ScriptKind::Change,
                        )
                    });
                    moved.map_err(|problem| if part == 0 { problem } else { Problem::Halfway })?;
                }
                Ok(())
            })
        }
    }

    /// Every script that Ibis sends to Word, compiled in Word's own terms and not
    /// run. A script that doesn't compile does nothing, and only a Mac with Word
    /// can tell: `scripts/dev.sh check pull` runs this there.
    #[cfg(test)]
    mod compiling {
        use super::*;
        use ibis_engine::word::StyleDocument as _;
        use ibis_engine::{FieldEdit, FieldIndent};
        use std::cell::RefCell;
        use std::collections::BTreeSet;

        thread_local! {
            static SCRIPTS: RefCell<Option<BTreeSet<String>>> = const { RefCell::new(None) };
        }

        /// Whether this thread only collects its scripts.
        pub(super) fn only(source: &str) -> bool {
            SCRIPTS.with_borrow_mut(|scripts| scripts.as_mut().map(|all| all.insert(source.to_owned())).is_some())
        }

        // A sandboxed compiler has no Launch Services connection to resolve
        // an application name. Load the installed dictionary directly.
        pub(super) fn word_terms(source: &str) -> String {
            source.replace(
                r#"application "Microsoft Word""#,
                r#"application "/Applications/Microsoft Word.app""#,
            )
        }

        fn edit(id: &str, spans: &[&str], indent: bool, code_only: bool) -> Edit {
            let expect = "ADDIN ZOTERO_ITEM CSL_CITATION {}";
            Edit {
                id: id.into(),
                expect: expect.into(),
                old_text: "(Vale, 2024)".into(),
                code: expect.into(),
                text: "(Fen, 2023)".into(),
                spans: spans.iter().map(|flags| (1, 4, (*flags).to_owned())).collect(),
                indent: indent.then_some(FieldIndent {
                    left_points: 36,
                    first_line_points: -36,
                }),
                code_only,
                source: FieldEdit {
                    remove_note: false,
                    heading: None,
                    id: id.into(),
                    expect: expect.into(),
                    code: expect.into(),
                    paragraphs: Vec::new(),
                    text: String::new(),
                    indent: None,
                    code_only,
                },
            }
        }

        fn scripts() -> BTreeSet<String> {
            SCRIPTS.set(Some(BTreeSet::new()));
            let mut seen = 0;
            // The answers are empty, so a step can stop after its script went out.
            let mut sent = |what: &str| {
                let now = SCRIPTS.with_borrow(|all| all.as_ref().unwrap().len());
                assert!(now > seen, "{what} sent no script of its own");
                seen = now;
            };
            osascript(read::COMMENTS, &[], ScriptKind::Read).unwrap();
            sent("comment places");
            let mut word = Word::front(None, None).unwrap();
            word.bound = Some(read::Bound::invented());
            word.mark("pause").unwrap();
            sent("Track Changes");
            assert!(word.capture(false).is_err());
            sent("the place of the cursor");
            word.opening = Some("invented".into());
            word.selection = Some((
                Selection {
                    start: 0,
                    end: 0,
                    enclosing: 0,
                    field: None,
                },
                WordPlacement {
                    selection: WordSelection::Caret,
                    paragraph: WordParagraph::default(),
                    previous: None,
                    next: None,
                    outline: Vec::new(),
                    preceding: String::new(),
                    following: String::new(),
                },
            ));
            let citation = WordInsertion::Citation {
                code: "ADDIN ZOTERO_ITEM CSL_CITATION {}".into(),
                footnote: false,
                raised: false,
            };
            word.put(citation, "Invented", &[]).unwrap();
            sent("a new field");
            let prefs = [("ZOTERO_PREF_1".to_owned(), "a".to_owned())];
            // Text, a footnote and an endnote, with every kind of formatting.
            let formats = ["i", "b", "c", "u", "p", "s"];
            let edits = [
                edit("b1", &formats, false, false),
                edit("n1.1", &formats, true, false),
                edit("e1.1", &[], false, true),
            ];
            word.write(Some(&prefs), &edits).unwrap();
            sent("writing");
            let ids = ["b1".to_owned(), "n1.1".into()];
            assert!(word.places(true, &ids).is_err());
            sent("the places of a restyle");
            let body = moves::by_place(true, &["b1".to_owned()]);
            let reply = format!("the way {}0{}one{}", moves::UNIT, moves::UNIT, moves::RECORD);
            word.moving = moves::measured(&body, &reply).unwrap();
            let step = MoveStep::ToNote {
                id: "b1".into(),
                remove: String::new(),
            };
            word.convert(&[step]).unwrap();
            sent("moving citations");
            let snapshot = Snapshot {
                name: String::new(),
                prefs: Some(String::new()),
                fields: Vec::new(),
                notes: 0,
                tracked: false,
            };
            word.guard_style_ranges(&snapshot, true).unwrap();
            sent("the look before going back to a style");
            word.write(Some(&prefs), &[edit("b1", &[], false, false)]).unwrap();
            sent("going back to a style");

            SCRIPTS.take().unwrap()
        }

        // Word's compiler accepts an unbound name. Check the locals of
        // each handler separately, including both forms of writeField.
        fn unbound(source: &str) -> BTreeSet<String> {
            let terms =
                "active after alias all and applescript application as at auto before beginning scope bold bookmark
                bookmarks boolean by caps case character characters class code color comment comments considering
                contain contains content contents count create current custom date delete delimiters depth
                diacriticals div document documents does double else end endnote endnotes entry_index equal
                error every exists exit false field fields file first font footnote footnotes format from full
                get global greater hidden highlight hyperlink hyphens id if in indent index information inline
                insert integer is italic item items last left length less level line linefeed list locked main
                make missing move my name new no non none normal not note number object objects of on only or
                out outline paragraph paragraphs posix properties property protection punctuation quote range
                read real reference repeat result return reverse revision revisions seconds select selection set shapes
                show single size small space start starts story strike string style subscript superscript tab
                tables tell text than then through thru timeout times to track true try type underline utf8 value
                variable while white window windows with word heading utf";
            let mut unknown = BTreeSet::new();
            let mut bound = BTreeSet::new();
            let mut handler = String::new();
            let mut branches = Vec::new();
            for line in source.lines() {
                let line = line
                    .split("--")
                    .next()
                    .unwrap()
                    .split('"')
                    .step_by(2)
                    .collect::<Vec<_>>()
                    .join(" ");
                let tokens: Vec<_> = line
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()))
                    .collect();
                if line.starts_with("on ") {
                    handler = tokens[1].to_owned();
                    branches.clear();
                    bound.clear();
                    bound.extend(tokens.iter().skip(1).map(|s| s.to_string()));
                    continue;
                }
                if line.starts_with("end ") || handler.is_empty() {
                    continue;
                }
                // An assignment on a path that returns (such as deleting
                // a note) cannot supply the later formatting path.
                match tokens.as_slice() {
                    ["if", .., "then"] => branches.push(bound.clone()),
                    ["end", "if"] => {
                        branches.pop();
                    }
                    ["return"] if !branches.is_empty() => bound.clone_from(branches.last().unwrap()),
                    _ => {}
                }
                for (i, &name) in tokens.iter().enumerate() {
                    let after = &tokens[i + 1..];
                    match name {
                        "set" if after.get(1) == Some(&"to") || line.contains("set {") => {
                            bound.extend(after.iter().take_while(|s| **s != "to").map(|s| s.to_string()));
                        }
                        "repeat" if after.first() == Some(&"with") => {
                            bound.insert(after[1].to_owned());
                        }
                        "global" | "local" => bound.extend(after.iter().map(|s| s.to_string())),
                        "error" if i == 1 && tokens[0] == "on" => bound.extend(after.iter().map(|s| s.to_string())),
                        _ => {}
                    }
                    if name == "body" && line.contains("outline level body text")
                        || bound.contains(name)
                        || i > 0 && tokens[i - 1] == "my"
                        || terms
                            .split_whitespace()
                            .any(|term| term.eq_ignore_ascii_case(name.trim_end_matches(|c: char| c.is_ascii_digit())))
                        || name == "ibisLimit"
                        || name == "s" && line.contains("AppleScript's")
                    {
                        continue;
                    }
                    unknown.insert(format!("{handler}: {name}"));
                }
            }
            unknown
        }

        #[test]
        fn every_handler_has_its_arguments() {
            let mut missing = BTreeSet::new();
            for script in scripts() {
                let source = bounded(&script, "end", Duration::from_secs(30));
                missing.extend(unbound(&source));
            }
            assert!(missing.is_empty(), "{missing:?}");
            let broken = FIELDS.replace("writeField(argv, d,", "writeField(argv,");
            assert!(unbound(&broken).iter().any(|s| s.ends_with(": d")));
        }

        #[test]
        #[ignore = "needs Microsoft Word for Mac"]
        fn every_script_for_word_compiles() {
            let folder = tempfile::tempdir().unwrap();
            let refused: Vec<_> = scripts()
                .iter()
                .filter_map(|source| {
                    let script = folder.path().join("invented.applescript");
                    std::fs::write(&script, word_terms(source)).unwrap();
                    let done = Command::new("/usr/bin/osacompile")
                        .arg("-o")
                        .arg(folder.path().join("invented.scpt"))
                        .arg(&script)
                        .output()
                        .unwrap();
                    let said = String::from_utf8_lossy(&done.stderr);
                    (!done.status.success()).then(|| format!("{said}\n{source}"))
                })
                .collect();
            assert!(refused.is_empty(), "{}", refused.join("\n"));
        }
    }

    #[cfg(test)]
    #[test]
    fn a_changed_opening_stops_before_word_gets_the_first_write() {
        let (same, _) = BOUND_DOCUMENT.split_once("on checkBoundDocument").unwrap();
        let (guard, _) = INSERT.split_once("  tell application").unwrap();
        let source = format!(
            r#"{same}
on editableDocument(argv)
  return "Invented.docx"
end editableDocument
on locationData(args)
  return item 2 of args
end locationData
on run argv
{guard}
  return "write"
end run"#
        );
        let attempt = |now| {
            osascript(
                &source,
                &[
                    "Invented.docx",
                    now,
                    "7",
                    "0",
                    "n1|14|14|Reef.",
                    "n1",
                    "14",
                    "",
                    "0",
                    "token",
                ],
                ScriptKind::Read,
            )
        };
        assert_eq!(attempt("n1|14|14|Reef."), Ok("write".into()));
        for changed in ["e1|14|14|Reef.", "n1|15|15|Reef.", "n1|12|14|Reef.", "n1|14|14|reef."] {
            assert_eq!(attempt(changed), Err(Problem::Changed));
        }
    }

    #[test]
    fn interruption_is_only_a_warning() {
        let mut word = Word::front(None, None).unwrap();
        assert_eq!(word.notice(), None);
        word.stopped = true;
        let message = word.notice().unwrap();
        assert!(message.contains("Undo") && message.contains("Track Changes"));
        assert!(!message.contains("back on"));
        word.resumed = true;
        assert!(word.notice().unwrap().contains("back on"));
    }

    #[test]
    fn only_the_current_writer_can_resume_tracking() {
        let (_, bound) = TRACK
            .split_once("if not my isSame(full name of d, fileNameAtOpen)")
            .unwrap();
        let (guard, _) = bound.split_once("set track revisions of d to true").unwrap();
        assert!(guard.contains("if not my isSame(variable value of variable"));
        assert!(!guard.contains("make new variable"));
        assert!(!TRACK.contains("field code"));
        assert!(!TRACK.contains("footnote"));
    }

    #[test]
    fn word_pinned_probe_ignores_the_moving_selection_and_checks_before_field_creation() {
        let (u, r) = (moves::UNIT, moves::RECORD);
        let mut word = Word::front(None, None).unwrap();
        word.remember(format!("T{u}n1{r}O{u}0{r}E{u}0{r}L{u}An {r}S{u}3{u}8{u}An atlas{r}"))
            .unwrap();
        assert_eq!(word.point().unwrap().position, 8);
        assert_eq!(word.left.unwrap().before, "An ");
        let (before, _) = INSERT.split_once("set placed to my insertField").unwrap();
        assert!(before.contains("storyID, pointText}"));
        assert_eq!(before.matches("my locationData(probe)").count(), 2);
        assert!(PLACEMENT.contains("if pinned then return out"));
    }

    #[test]
    fn the_raised_mark_before_a_note_caret_reaches_the_plan() {
        let (u, r) = (moves::UNIT, moves::RECORD);
        for story in ["n1", "e1"] {
            let mut word = Word::front(None, None).unwrap();
            word.remember(format!("T{u}{story}{r}E{u}0{r}S{u}44{u}44{u}Words1\u{2}{r}"))
                .unwrap();
            let (_, place) = word.selection.unwrap();
            let steps = placement(
                &place,
                WordInsertion::Citation {
                    code: "ADDIN".into(),
                    footnote: false,
                    raised: true,
                },
            )
            .unwrap();
            assert!(matches!(steps.first(), Some(WordStep::InsertText { text }) if text == " "));
        }
    }

    #[test]
    fn a_raised_mark_ahead_survives_the_trip_to_the_spacing_plan() {
        let (u, r) = (moves::UNIT, moves::RECORD);
        let mut word = Word::front(None, None).unwrap();
        word.remember(format!("A{u}\u{2}{r}E{u}0{r}S{u}5{u}5{u}Words{r}"))
            .unwrap();
        let (_, place) = word.selection.unwrap();
        let steps = placement(
            &place,
            WordInsertion::Citation {
                code: "ADDIN".into(),
                footnote: false,
                raised: true,
            },
        )
        .unwrap();
        assert!(matches!(steps.last(), Some(WordStep::InsertText { text }) if text == " "));
    }

    #[test]
    fn a_new_occupant_cannot_inherit_a_measured_move() {
        for id in ["b1", "n1.1"] {
            let mut word = Word::front(None, None).unwrap();
            let field = DocField {
                id: id.into(),
                code: "old".into(),
                text: "shown".into(),
                ..DocField::default()
            };
            let snapshot = Snapshot::new("Invented".into(), vec![], vec![field]);
            let place = CitationPlace {
                ids: vec![id.into()],
                outside: Some(String::new()),
                ..CitationPlace::default()
            };
            word.moving
                .push((place, if id == "b1" { "new\nshown" } else { "shown\nnew" }.into()));
            assert_eq!(word.check_places(&snapshot), Err(Problem::Changed));
        }
    }

    #[test]
    fn a_body_without_notes_orders_the_caret_and_fields_by_number() {
        let (u, r) = (moves::UNIT, moves::RECORD);
        let mut word = Word::front(None, None).unwrap();
        let reply = format!("T{u}{r}O{u}7{r}E{u}0{r}S{u}8012{u}8012{u}Words{r}");
        word.remember(reply).unwrap();
        word.last = Some(read::Survey::default());
        assert_eq!(word.body_point(), Some(7));
    }

    #[test]
    fn the_note_story_decides_which_of_three_identical_citations_to_replace() {
        let (u, r) = (moves::UNIT, moves::RECORD);
        let fields = ["b1", "n1.1", "e1.1"].map(|id| DocField {
            id: id.into(),
            at: 11,
            code: ibis_engine::word::PLACEHOLDER.into(),
            note: u32::from(id != "b1"),
            ..DocField::default()
        });
        let snapshot = Snapshot::new("Invented".into(), Vec::new(), fields.to_vec());
        for story in ["n1", "e1"] {
            let mut word = Word::front(None, None).unwrap();
            let id = format!("{story}.1");
            let reply = format!("T{u}{story}{r}I{u}{id}{r}F{u}10{u}80{u}94{u}Vale{r}E{u}1{r}S{u}82{u}82{u}Words{r}");
            word.remember(reply).unwrap();
            assert_eq!(word.selected_citation(&snapshot), Ok(None));
            word.offered = true;
            assert_eq!(word.selected_citation(&snapshot), Ok(Some(id)));
            assert_eq!(word.body_point(), None);
        }
    }

    #[test]
    fn quoted_titles_never_become_field_instructions() {
        let (_, text) = INSERT_FIELD.split_once("set initialText to shown").unwrap();
        let (choice, _) = text.split_once("set madeAt to p").unwrap();
        let script = format!(
            "on run argv\nset shown to item 1 of argv\nset initialText to shown\n{choice}\nreturn instruction\nend run"
        );
        for title in ["\"Map\"", "“Map”", "„Map‟", "«Map»"] {
            assert_eq!(osascript(&script, &[title], ScriptKind::Read).unwrap(), "");
        }
        assert_eq!(osascript(&script, &["Map"], ScriptKind::Read).unwrap(), "\"Map\"");
    }

    #[test]
    fn insertion_preserves_a_result_separator_and_anchors_new_notes() {
        assert!(INSERT_FIELD.contains("field type:field auto text list, field text:instruction"));
        assert!(INSERT_FIELD.contains("if initialText is not \"\" then set instruction"));
        assert!(INSERT_FIELD.contains("set content of field code of f to code"));
        assert!(INSERT_FIELD.contains("make new footnote at d with properties {text range:spot}"));
    }

    #[cfg(test)]
    #[test]
    fn insertion_only_claims_the_field_at_the_caret() {
        assert!(INSERT_FIELD.contains("start of content of field code of field k of fieldZone) is (p + 1)"));
    }

    #[test]
    fn hidden_note_targets_stay_and_the_range_recovers_its_setting() {
        let script = r#"
on includeHidden(r, wanted)
  if wanted is false and item 2 of r is "retry" then
    set item 2 of r to "none"
    error number -1728
  end if
  if wanted is not missing value and item 2 of r is not "ignored" then set item 1 of r to wanted
  return item 1 of r
end includeHidden

on enclosingBookmark(r)
  if item 2 of r is "linked mark" then return 1
  return 0
end enclosingBookmark

on bookmarkCount(r)
  if item 2 of r is "busy" then error number -1728
  if item 1 of r and item 2 of r is "_Ref123" then return 1
  return 0
end bookmarkCount

on run argv
  repeat with wasShowing in {false, true}
    set r to {contents of wasShowing, "_Ref123"}
    if my noBookmarks(r) or item 1 of r is not (contents of wasShowing) then error number -1
    set item 2 of r to "linked mark"
    if my noBookmarks(r) or item 1 of r is not (contents of wasShowing) then error number -7
    set item 2 of r to "none"
    if not my noBookmarks(r) or item 1 of r is not (contents of wasShowing) then error number -2
  end repeat
  if my noBookmarks({false, "ignored"}) then error number -3
  set r to {false, "retry"}
  if not my noBookmarks(r) or item 1 of r then error number -6
  set r to {false, "busy"}
  try
    my noBookmarks(r)
    error number -4
  on error number code
    if code is not -1728 or item 1 of r then error number -5
  end try
  return ""
end run"#;
        osascript(&format!("{BOOKMARKS}{script}"), &[], ScriptKind::Read).unwrap();
    }

    #[test]
    fn a_second_copy_cannot_hide_a_change_to_the_first() {
        let script = r#"
on readCopy(d, fieldNumber, gapSize)
  return item fieldNumber of d
end readCopy

on run argv
  set placedFields to {{1, "A" & linefeed & "Vale", ""}, {2, "B" & linefeed & "Fen", " "}}
  set a to {"A" & linefeed & "Vale", 0, 6, "", true}
  set b to {"B" & linefeed & "Fen", 6, 13, " ", true}
  if item 1 of argv is "edited" then set item 1 of a to "A" & linefeed & "vale"
  if item 1 of argv is "code" then set item 1 of a to "C" & linefeed & "Vale"
  if item 1 of argv is "gap" then set item 4 of b to "x"
  if item 1 of argv is "revised" then set item 5 of a to false
  if item 1 of argv is "moved" then set item 3 of a to 5
  if item 1 of argv is "deleted" then set a to b
  my checkCopies({a, b}, placedFields, 13)
  return ""
end run"#;
        let source = format!("{CHECK_COPIES}{script}");
        assert_eq!(osascript(&source, &["unchanged"], ScriptKind::Change).unwrap(), "");
        for risk in ["edited", "code", "gap", "revised", "moved", "deleted"] {
            assert_eq!(
                osascript(&source, &[risk], ScriptKind::Change),
                Err(Problem::Word(Some(-2700)))
            );
        }
    }

    #[cfg(test)]
    #[test]
    fn a_refused_apple_event_names_the_automation_setting() {
        assert!(problem(-1743, ScriptKind::Change).sentence().contains("Automation"));
        assert_eq!(problem(-50, ScriptKind::Read), Problem::Word(Some(-50)));
    }

    #[test]
    fn marked_script_preserves_text_and_error_numbers() {
        let script = r#"on run argv
  if (count of argv) is 1 then return item 1 of argv
  error "failure: detail" number ((item 2 of argv) as integer)
end run"#;
        for text in ["", "日本語\nΔ\nIBIS-00000000000000000000000000000000\n"] {
            assert_eq!(osascript(script, &[text], ScriptKind::Read).unwrap(), text);
        }
        for (number, expected) in [
            ("-600", Problem::NoDocument),
            ("-128", Problem::Changed),
            ("-1743", Problem::Automation),
            ("-1712", Problem::ChangeUnconfirmed),
            ("9001", Problem::Selection),
            ("9002", Problem::Protected),
        ] {
            assert_eq!(osascript(script, &["", number], ScriptKind::Change), Err(expected));
        }
    }

    #[test]
    fn restore_style_has_no_selection_or_formatting_writes() {
        let source = fields_script(true, false).unwrap();
        for forbidden in [
            "select ",
            "selection",
            "resetFont",
            "paragraph format",
            "set track revisions",
            "delete ",
        ] {
            assert!(!source.contains(forbidden), "{forbidden}");
        }
        for property in [
            "name",
            "font size",
            "color index",
            "italic",
            "bold",
            "small caps",
            "superscript",
            "subscript",
            "underline",
        ] {
            assert!(STYLE_GUARDS.contains(&format!("{property} of p")));
        }
        // Compile the actual entry point, without sending an event to Word.
        let compile = source.replacen("on run argv", "on run argv\n  return \"\"", 1);
        osascript(&compiling::word_terms(&compile), &[], ScriptKind::Read).unwrap();
    }

    #[test]
    fn restore_style_rechecks_each_write_and_reports_late_refusals_as_partial() {
        // Run the real batch with a stand-in that records exactly how far it got.
        let script = format!(
            r#"
property eventsSeen : ""
property failAt : ""
property failNumber : 0

on recordStep(letter)
  set eventsSeen to eventsSeen & letter
  if eventsSeen is failAt then error number failNumber
end recordStep

on checkedStory(argv, fieldTotal, expectedPrefs)
  if fieldTotal is not 2 or expectedPrefs is not "current" then error number -1700
  my recordStep("P")
  return "paper"
end checkedStory

on checkedField(argv, fieldNo, expectedCode, expectedText)
  if expectedText is not ("old" & fieldNo) then error number -1700
  if expectedCode is ("code" & fieldNo) then
    my recordStep("F")
  else if expectedCode is item fieldNo of {{"a", "b"}} then
    my recordStep("T")
  else
    error number -1700
  end if
  return fieldNo
end checkedField

on writeResult(f, newText)
  my recordStep("R")
end writeResult

on writeCode(f, newCode)
  my recordStep("C")
end writeCode

on writePreferences(d, pieces)
  if pieces is not {{"key", "updated"}} then error number -1700
  my recordStep("W")
end writePreferences
on editableDocument(argv)
  return "paper"
end editableDocument
{BATCH}
{PLAIN_FIELDS}
on run argv
  set failAt to item 1 of argv
  set failNumber to item 2 of argv as integer
  my applyFields({{"doc", "path", "1", "2", "key", "updated", "current", "2", "b", "1", "", "code1", "old1", "a", "new1", "", "", "", "0", "", "", "b", "2", "", "code2", "old2", "b", "new2", "", "", "", "0", "", ""}})
  return eventsSeen
end run"#
        );
        let run = |step, code| osascript(&script, &[step, code], ScriptKind::Change);
        assert_eq!(run("", "0").unwrap(), "FFPFCTRFCTRPW");
        assert_eq!(run("FFP", "-128"), Err(Problem::Changed));
        assert_eq!(run("FFPF", "9002"), Err(Problem::Protected));
        for (step, code) in [
            ("FFPFCT", "-128"),
            ("FFPFCTRF", "9002"),
            ("FFPFCTRF", "-600"),
            ("FFPFCTRFCTRP", "-128"),
            ("FFPFCTRFCTRPW", "-600"),
        ] {
            assert_eq!(run(step, code), Err(Problem::Halfway));
        }
    }

    #[test]
    fn undo_knows_only_the_automatic_note_prefix() {
        let script = format!(
            r#"{NOTE_BODY}
on run argv
  return my justCitation(item 1 of argv, "Fen.")
end run"#
        );
        for (body, alone) in [
            ("\u{2} Fen.", true),
            (" Fen.", true),
            ("Fen.", true),
            ("\u{2} Fen. ", false),
            ("  Fen.", false),
            ("Fen. Words.", false),
            ("Fen.\r", false),
        ] {
            assert_eq!(
                osascript(&script, &[body], ScriptKind::Read).unwrap(),
                alone.to_string()
            );
        }
    }

    #[test]
    fn a_revision_can_hold_a_field_after_the_batch_was_checked() {
        assert!(FIELDS.contains("my rangeState(f)"));
        // A revision appears between the preflight and a write.
        let script = format!(
            r#"
property seen : 0
property failAt : 0
on editableDocument(argv)
  return "paper"
end editableDocument
on verifyStory(argv, d, fieldTotal, expectedPrefs)
end verifyStory
on verifyField(argv, d, k, parts)
  set seen to seen + 1
  if seen is failAt then error number -128
  return k
end verifyField
on writeField(argv, d, f, k, parts)
end writeField
{BATCH}
on run argv
  set failAt to item 1 of argv as integer
  my applyFields({{"doc", "path", "1", "0", "", "2", "b", "1", "", "x", "a", "y", "b", "", "", "", "0", "", "", "b", "2", "", "x", "a", "z", "c", "", "", "", "0", "", ""}})
  return ""
end run"#
        );
        for (at, expected) in [("3", Problem::Changed), ("4", Problem::Halfway)] {
            assert_eq!(osascript(&script, &[at], ScriptKind::Change), Err(expected));
        }
    }

    #[cfg(test)]
    #[test]
    fn a_field_reads_the_font_once_and_only_spans_need_the_range_start() {
        let field = FIELDS;
        assert_eq!(field.matches("my resetFont(r)").count(), 1);
        assert!(!field.contains("font object of r"));
        // Once for the spans, and once for a heading Ibis writes over the list.
        assert_eq!(field.matches("start of content of r").count(), 2);
        assert!(field.contains(r#"if spans is not "" then set base to start of content of r"#));

        let font = font_handler().ok().unwrap();
        assert_eq!(font.matches("properties of font object of r").count(), 1);
        let writes: Vec<_> = font
            .lines()
            .filter(|line| line.contains("font object of r") && !line.contains("properties of"))
            .map(str::trim)
            .collect();
        assert_eq!(
            writes,
            [
                "if needsChange then set italic of font object of r to false",
                "if needsChange then set bold of font object of r to false",
                "if needsChange then set small caps of font object of r to false",
                "if needsChange then set underline of font object of r to underline none",
                "if needsChange then set superscript of font object of r to false",
                "if needsChange then set subscript of font object of r to false",
            ]
        );
    }

    #[cfg(test)]
    #[test]
    fn styling_never_takes_the_writers_selection() {
        for script in [CONVERT, INSERT, INSERT_FIELD] {
            assert!(!script.contains("select "));
            assert!(!script.contains("type text selection"));
        }
        for id in ["b16", "n2.1", "e3.1"] {
            let script = FIELDS;
            let [kind, number, field] = moves::asked(&[id.to_owned()]);
            assert_eq!(
                format!(
                    "{kind}{number}{}",
                    if field.is_empty() { field } else { format!(".{field}") }
                ),
                id
            );
            assert!(script.contains("word 1 of segmentRange"));
            assert!(!script.contains("select"));
        }
    }

    #[cfg(test)]
    fn fallback_with_failure(check: &str) -> String {
        // Exercise the real fallback without opening Word. The other
        // citation must still be read after one range query fails.
        let (_, handler) = TRACKED_AS.split_once("on rangeState(f)").unwrap();
        let (fallback, _) = handler.split_once("end rangeState").unwrap();
        let script = format!(
            r#"
on rangeState(f){fallback}
end rangeState
on isDeleted(f)
  if f is "bad" and "{check}" is "deleted" then error number -1700
  return false
end isDeleted
on heldText(f)
  if f is "bad" and "{check}" is "held" then error number -1700
  return ""
end heldText
on run argv
  return my rangeState("bad") & "/" & my rangeState("good")
end run
"#
        );
        osascript(&script, &[], ScriptKind::Read).unwrap()
    }

    #[test]
    fn an_unreadable_deletion_holds_only_its_citation() {
        assert_eq!(fallback_with_failure("deleted"), "held/");
    }

    #[test]
    fn an_unreadable_result_holds_only_its_citation() {
        assert_eq!(fallback_with_failure("held"), "held/");
    }

    #[cfg(test)]
    #[test]
    fn the_script_stops_even_without_its_parent() {
        let script = "on run argv\n  set ibisLimit to current date\n  repeat with i from 1 to 2\n    return \"too late\"\n  end repeat\nend run";
        assert_eq!(
            osascript(script, &[], ScriptKind::Change),
            Err(Problem::ChangeUnconfirmed)
        );
    }

    #[test]
    fn a_hung_word_script_returns_a_timeout() {
        for (kind, expected) in [
            (ScriptKind::Read, Problem::ReadTimedOut),
            (ScriptKind::Change, Problem::ChangeUnconfirmed),
        ] {
            let mut command = Command::new("/bin/sleep");
            command.arg("2");
            let result = run_script(command, "", Duration::from_millis(100), kind);
            assert_eq!(result, Err(expected));
        }
        assert_eq!(problem(-1712, ScriptKind::Read), Problem::ReadTimedOut);
    }
}

#[test]
fn powershell_functions_name_their_inputs() {
    // Builtins, script constants, the timer and the two collections
    // scoped to a story by Read-Document.
    let outer = "true false null matches _ script:trackingOff deletion insertion styles revisionsPerField timer times changes comments";
    let mut unknown = Vec::new();
    for part in include_str!("windows.ps1").split("\nfunction ").skip(1) {
        let (body, _) = part.split_once("\n}").unwrap();
        let mut locals: std::collections::BTreeSet<_> = outer.split_whitespace().collect();
        for (i, line) in body.lines().enumerate() {
            for tail in line.split('#').next().unwrap().split('$').skip(1) {
                let name = tail
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != ':')
                    .next()
                    .unwrap();
                let rest = tail[name.len()..].trim_start();
                if i == 0 || rest.starts_with('=') || rest.starts_with("in ") {
                    locals.insert(name);
                } else if !name.is_empty() && !locals.iter().any(|v| v.eq_ignore_ascii_case(name)) {
                    unknown.push((body.lines().next().unwrap(), name));
                }
            }
        }
    }
    assert!(unknown.is_empty(), "{unknown:?}");
}

/// PowerShell's -EncodedCommand is padded standard Base64 of UTF-16LE, without a BOM.
#[cfg(any(windows, test))]
fn encoded(script: &str) -> String {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    STANDARD.encode(script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>())
}

#[test]
fn powershell_command_preserves_utf16le_and_padding() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    for (script, expected, bytes) in [
        ("é", "6QA=", &[0xe9, 0x00][..]),
        ("ab", "YQBiAA==", &[97, 0, 98, 0]),
        ("A📚", "QQA92Nrc", &[65, 0, 0x3d, 0xd8, 0xda, 0xdc]),
    ] {
        let command = encoded(script);
        assert_eq!(command, expected);
        assert_eq!(STANDARD.decode(command).as_deref(), Ok(bytes));
    }
}

#[cfg(test)]
#[path = "revision_tests.rs"]
mod revision_tests;

#[cfg(windows)]
mod windows {
    use super::*;
    use ibis_engine::word::PREF;
    use ibis_engine::word::WordCursor;
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write as _};
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

    const SCRIPT: &str = include_str!("windows.ps1");
    /// Ends the script on standard input; the requests follow it.
    const SCRIPT_END: &str = "# ibis-script-end";
    /// The script outgrew the 32,767 characters of a Windows command line as an
    /// `-EncodedCommand`, so this loader reads it from standard input up to
    /// [`SCRIPT_END`] and runs it on the same input. UTF-8 is set before the first
    /// read: setting it later drops what the reader already holds.
    const LOADER: &str = "$u = [Text.UTF8Encoding]::new($false); [Console]::InputEncoding = $u; \
        [Console]::OutputEncoding = $u; $s = [Text.StringBuilder]::new(); \
        while (($l = [Console]::In.ReadLine()) -cne '# ibis-script-end') { if ($null -eq $l) { exit 1 }; \
        [void]$s.AppendLine($l) }; . ([ScriptBlock]::Create($s.ToString()))";

    /// Word for Windows, through one Windows PowerShell for the whole command.
    pub(crate) struct Word {
        child: Child,
        input: ChildStdin,
        output: BufReader<ChildStdout>,
        pending: Option<Value>,
        notes_before: u32,
        note: Option<(String, i64, i64)>,
        opened: Option<WordCursor>,
        placement: Option<(Selection, WordPlacement)>,
        window: Option<i32>,
        document_digest: Option<String>,
    }

    impl Drop for Word {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Word {
        pub(crate) fn front(window: Option<i32>, document_digest: Option<String>) -> Result<Self, Problem> {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let root = std::env::var_os("SystemRoot")
                .map(std::path::PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
            let mut child = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
                .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded(LOADER)])
                .env_remove("PSModulePath") // PowerShell 7's modules are not for this one.
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| Problem::Word(None))?;
            let mut input = child.stdin.take().ok_or(Problem::Word(None))?;
            write!(input, "{SCRIPT}\n{SCRIPT_END}\n")
                .and_then(|()| input.flush())
                .map_err(|_| Problem::Word(None))?;
            let output = BufReader::new(child.stdout.take().ok_or(Problem::Word(None))?);
            Ok(Self {
                child,
                input,
                output,
                pending: None,
                notes_before: 0,
                note: None,
                opened: None,
                placement: None,
                window,
                document_digest,
            })
        }

        pub(in crate::word) fn offer(&mut self) -> Result<Offer, Problem> {
            let citation = self.baseline()?;
            let snapshot = self.read()?;
            let (here, style) = snapshot.offer(citation);
            Ok(Offer {
                here,
                style,
                undo: self.settings().and_then(|path| snapshot.undo_offer(&path)),
            })
        }

        pub(in crate::word) fn baseline(&mut self) -> Result<Option<i64>, Problem> {
            let data = self.ask("cursor", json!({}))?;
            let mut point = Self::location(&data)?;
            let mut cursor: Selection = serde_json::from_value(data[0].clone()).map_err(|_| Problem::Word(None))?;
            cursor.outside_edge(&mut point.before);
            point.position = cursor.end;
            point.enclosing = cursor.enclosing;
            let left = data[0]["left"].as_str().map(|before| InsertionPoint {
                before: before.to_owned(),
                position: cursor.start,
                ..point.clone()
            });
            self.opened = Some(WordCursor {
                start: cursor.start,
                point,
                left,
                length: data[0]["length"].as_i64().ok_or(Problem::Changed)?,
            });
            Ok(cursor.citation().map(|before| before + 1))
        }

        pub(in crate::word) fn at_return(&mut self) -> Result<Option<ibis_engine::Asked>, Problem> {
            let base = self.opened.take().ok_or(Problem::Changed)?;
            let citation = self.baseline()?;
            let place = base.resolve(self.opened.take().ok_or(Problem::Changed)?)?;
            if place.point.enclosing != 0 {
                let at = citation
                    .filter(|_| place.point.story.is_empty())
                    .ok_or(Problem::Selection)?;
                return self.read()?.citation_at(at).map(Some).ok_or(Problem::Changed);
            }
            self.opened = Some(place);
            Ok(None)
        }

        fn location(data: &Value) -> Result<InsertionPoint, Problem> {
            let points = &data[0];
            Ok(InsertionPoint {
                story: points["story"].as_str().ok_or(Problem::Changed)?.to_owned(),
                position: points["end"].as_i64().ok_or(Problem::Changed)?,
                before: data[1]["preceding"].as_str().ok_or(Problem::Changed)?.to_owned(),
                enclosing: points["enclosing"].as_u64().ok_or(Problem::Changed)? as usize,
                prior: points["notesBefore"].as_i64().ok_or(Problem::Changed)?,
            })
        }

        fn ask(&mut self, action: &'static str, data: Value) -> Result<Value, Problem> {
            let started = crate::mcp::operation_start();
            let reply = self.request(action, data, started.is_some());
            crate::mcp::operation_status(started, "word", action);
            reply
        }

        fn request(&mut self, action: &str, data: Value, timing: bool) -> Result<Value, Problem> {
            let mut request = json!({
                "action": action, "pref": PREF, "window": self.window,
                "documentDigest": self.document_digest,
            });
            if let (Some(request), Value::Object(data)) = (request.as_object_mut(), data) {
                request.extend(data);
            }
            // EOF, a broken pipe or a malformed reply can mean PowerShell
            // died with tracking suspended, before its finally block ran.
            let lost = || match action {
                "convert" | "write" => Problem::TrackingOff,
                _ => Problem::Word(None),
            };
            writeln!(self.input, "{request}")
                .and_then(|()| self.input.flush())
                .map_err(|_| lost())?;
            let mut line = String::new();
            self.output
                .read_line(&mut line)
                .ok()
                .filter(|read| *read > 0)
                .ok_or_else(lost)?;
            let mut reply: Value = serde_json::from_str(line.trim_start_matches('\u{feff}')).map_err(|_| lost())?;
            if timing {
                for phase in [
                    "check",
                    "scan",
                    "revisions",
                    "measure",
                    "move",
                    "notes",
                    "copy",
                    "format",
                    "batch",
                    "repaint",
                    "preferences",
                ] {
                    if let Some(ms) = reply["times"][phase].as_u64() {
                        let _ = writeln!(std::io::stderr(), "ibis operation=word status={phase} elapsed_ms={ms}");
                    }
                }
            }
            if reply["switched"] == true {
                return Err(Problem::Switched);
            }
            if reply["changed"] == true {
                return Err(Problem::Changed);
            }
            if reply["nodocument"] == true {
                return Err(Problem::NoDocument);
            }
            if reply["selection"] == true {
                return Err(Problem::Selection);
            }
            if reply["protected"] == true {
                return Err(Problem::Protected);
            }
            if reply["trackingOff"] == true {
                return Err(Problem::TrackingOff);
            }
            if reply["halfway"] == true {
                return Err(Problem::Halfway);
            }
            if reply["unconfirmed"] == true {
                return Err(Problem::ChangeUnconfirmed);
            }
            if let Some(error) = reply.get("error") {
                // Word is not running: MK_E_UNAVAILABLE.
                return Err(match error.as_i64() {
                    Some(-2147221021) => Problem::NoDocument,
                    code => Problem::Word(code),
                });
            }
            reply.get_mut("data").map(Value::take).ok_or_else(lost)
        }
    }

    fn text(value: &Value) -> String {
        value.as_str().map(str::to_owned).unwrap_or_default()
    }

    /// PowerShell writes a single item where a list was meant.
    fn list(value: &Value) -> Vec<Value> {
        match value {
            Value::Array(items) => items.clone(),
            Value::Null => Vec::new(),
            item => vec![item.clone()],
        }
    }

    impl Document for Word {
        fn host(&self) -> Option<ibis_engine::FieldsApp> {
            Some(ibis_engine::FieldsApp::Word)
        }
        fn read(&mut self) -> Result<Snapshot, Problem> {
            let data = self.ask("read", json!({}))?;
            let pieces = list(&data["pieces"])
                .iter()
                .map(|piece| (text(&piece["name"]), text(&piece["value"])))
                .collect();
            let fields = list(&data["fields"])
                .iter()
                .map(|field| DocField {
                    id: text(&field["id"]),
                    at: field["at"].as_i64().unwrap_or_default(),
                    new_note: false,
                    note: field["note"]
                        .as_u64()
                        .and_then(|note| u32::try_from(note).ok())
                        .unwrap_or_default(),
                    code: text(&field["code"]),
                    text: text(&field["text"]),
                    fixed: false,
                    held: field["held"].as_bool().unwrap_or_default(),
                    cause: serde_json::from_value(field["cause"].clone()).ok(),
                })
                .collect();
            Ok(Snapshot {
                notes: data["notes"].as_u64().unwrap_or_default() as usize,
                tracked: data["tracked"].as_bool().unwrap_or_default(),
                ..Snapshot::new(text(&data["name"]), pieces, fields)
            })
        }

        fn capture_placement(&mut self, bibliography: bool) -> Result<(), Problem> {
            let data = if let Some(WordCursor { point, left, .. }) = self.opened.take() {
                point.locate(left.as_ref(), |edge| {
                    let data = self.ask("placement", json!({"outline": false, "point": edge.position}))?;
                    Ok((Self::location(&data)?, data))
                })?
            } else {
                self.ask("placement", json!({ "outline": bibliography }))?
            };
            let story = data[0]["story"].as_str().ok_or(Problem::Changed)?;
            if !story.is_empty() {
                self.note = Some((
                    story.into(),
                    data[0]["anchor"].as_i64().ok_or(Problem::Changed)?,
                    data[0]["fieldsBefore"].as_i64().ok_or(Problem::Changed)?,
                ));
            }
            self.notes_before = data[0]["notesBefore"].as_u64().unwrap_or_default() as u32;
            self.placement = Some(serde_json::from_value(data).map_err(|_| Problem::Word(None))?);
            Ok(())
        }

        fn selected_citation(&self, snapshot: &Snapshot) -> Result<Option<String>, Problem> {
            let selection = &self.placement.as_ref().ok_or(Problem::Selection)?.0;
            let Some(before) = selection.citation() else {
                return Ok(None);
            };
            let field = snapshot.fields.iter().find(|f| f.note == 0 && f.at == before + 1);
            field.map(|f| Some(f.id.clone())).ok_or(Problem::Changed)
        }

        fn project(&mut self, before: &Snapshot, mut insert: WordInsertion) -> Result<(Snapshot, String), Problem> {
            let (selection, mut at) = self.placement.take().ok_or(Problem::NoDocument)?;
            let point = selection.point(&mut at.preceding).ok_or(Problem::Selection)?;
            let note = self
                .note
                .as_ref()
                .map(|(name, anchor, count)| (name.as_str(), *anchor, *count));
            headed(&at, &mut insert)?;
            let next = before.project_insertion(&mut insert, point, self.notes_before, note)?;
            self.pending = Some(json!({"steps":placement(&at, insert)?, "point":point}));
            Ok(next)
        }

        fn checks_last_read(&self) -> bool {
            // Both mutations build their field index while checking the snapshot.
            true
        }

        fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
            let edits: Vec<Value> = edits
                .iter()
                .map(|edit| {
                    json!({
                        "id": edit.id,
                        "expect": edit.expect,
                        "oldText": edit.old_text,
                        "code": edit.code,
                        "text": edit.text,
                        "spans": edit.spans.iter().map(|(start, end, flags)| json!([start, end, flags])).collect::<Vec<_>>(),
                        "indent": edit.indent,
                        "codeOnly": edit.code_only,
                        "removeNote": edit.source.remove_note,
                        "heading": edit.source.heading,
                    })
                })
                .collect();
            let pieces = prefs.map(|prefs| {
                prefs
                    .iter()
                    .map(|(name, value)| json!([name, value]))
                    .collect::<Vec<_>>()
            });
            let insert = self.pending.take();
            self.ask("write", json!({ "pieces": pieces, "edits": edits, "insert":insert }))
                .map_err(|problem| match problem {
                    Problem::Word(_) => Problem::ChangeUnconfirmed,
                    problem => problem,
                })?;
            Ok(())
        }

        fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem> {
            let places = self.ask("places", json!({ "notes": notes, "ids": ids }))?;
            serde_json::from_value(places).map_err(|_| Problem::Word(None))
        }

        fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem> {
            self.ask("convert", json!({ "steps": steps })).map(drop)
        }

        fn undo_step(&mut self, open: bool) -> Result<(), Problem> {
            self.ask(if open { "begin" } else { "end" }, json!({})).map(drop)
        }
    }

    #[cfg(test)]
    #[test]
    fn losing_the_helper_during_a_write_names_tracking() {
        // No request reaches Word. Close the helper before its first request.
        let mut word = Word::front(None, None).unwrap();
        word.child.kill().unwrap();
        word.child.wait().unwrap();
        for action in ["write", "convert"] {
            assert_eq!(word.ask(action, json!({})), Err(Problem::TrackingOff));
        }
        assert_eq!(word.ask("read", json!({})), Err(Problem::Word(None)));
    }

    /// Windows refuses a command line over 32,767 characters, and the script
    /// travels on standard input, where no line may end it early.
    #[cfg(test)]
    #[test]
    fn the_loader_fits_a_command_line_and_the_script_ends_once() {
        assert!(encoded(LOADER).len() < 4096);
        assert!(LOADER.contains(SCRIPT_END));
        assert!(!SCRIPT.lines().any(|line| line == SCRIPT_END));
    }

    /// The script's own functions, on a stand-in for a Word document with a
    /// citation deleted under Track Changes, two with a deletion inside, one of
    /// them inserted, and one only inserted.
    #[cfg(test)]
    #[test]
    fn tracking_goes_on_again_after_a_failure_and_a_deleted_citation_is_gone() {
        const TRY: &str = r"
function New-Range($start, $end, $text, $changes) {
  $range = [pscustomobject]@{ Start = $start; End = $end; Text = $text; Revisions = $changes }
  $range | Add-Member ScriptProperty Duplicate { New-Range $this.Start $this.End $this.Text $this.Revisions }
  $range | Add-Member ScriptMethod SetRange { param($from, $to) $this.Start = $from; $this.End = $to } -PassThru
}
function New-Field($start, $changes) {
  @{ Code = New-Range $start ($start + 5) ' ADDIN ZOTERO_ITEM ' $changes; Result = New-Range ($start + 6) ($start + 9) '(Vale)' $changes }
}
$all = @(@{ Type = 2; Range = New-Range 9 30 '' @() })
$part = @(@{ Type = 2; Range = New-Range 47 48 '' @() }, @{ Type = 1; Range = New-Range 39 60 '' @() })
$cut = @(@{ Type = 2; Range = New-Range 77 78 '' @() })
$new = @(@{ Type = 1; Range = New-Range 99 120 '' @() })
$fields = [pscustomobject]@{ Count = 4 }
$fields | Add-Member ScriptMethod Item { param($i) if ($i -eq 1) { New-Field 10 $all } elseif ($i -eq 2) { New-Field 40 $part } elseif ($i -eq 3) { New-Field 70 $cut } else { New-Field 100 $new } }
$said = @(Read-Fields $fields 'b' 0 | ForEach-Object { $_.id + $_.held })
$comments = @(@{ start = 107; end = 108 })
$said += (Read-Fields $fields 'e1.' 1 10 | Select-Object -Last 1).held
$doc = [pscustomobject]@{ TrackRevisions = $true }
try { Without-Tracking $doc { $script:during = $doc.TrackRevisions; throw 'stopped' } } catch { $said += [string]$_ }
[Console]::Out.Write(($said + $during + $doc.TrackRevisions) -join ' ')
";
        assert_eq!(run_functions(TRY), "b2True b3True b4False True stopped False True");
    }

    /// What the picker opens on: the citation around the cursor, as `cursor` answers it.
    #[cfg(test)]
    #[test]
    fn undo_keeps_a_note_with_more_than_its_automatic_space() {
        let check = r"
$mark = [string][char]2
foreach ($text in @('', ' ', $mark, ($mark + ' '), '  ', ($mark + ' Words'), ($mark + '  '))) {
  [Console]::Out.Write([int](Test-NotePrefix $text))
}
";
        assert_eq!(run_functions(check), "1111000");
    }

    #[cfg(test)]
    #[test]
    fn the_cursor_step_names_the_citation_it_stands_in() {
        const TRY: &str = r"
function New-Range($start, $end) {
  $range = [pscustomobject]@{ StoryType = 1; Start = $start; End = $end; Text = 'As shown (Vale)'; Fields = @{ Count = 0 } }
  $range | Add-Member ScriptMethod Collapse { param($to) $this.Start = $this.End } -PassThru
}
$paragraph = [pscustomobject]@{ Range = New-Range 0 40; Style = @{ NameLocal = 'Normal' }; OutlineLevel = 10 }
$paragraph | Add-Member ScriptMethod Previous { param($i) $null }
$paragraph | Add-Member ScriptMethod Next { param($i) $null }
$paragraphs = [pscustomobject]@{}
$paragraphs | Add-Member ScriptMethod Item { param($i) $paragraph }
$doc = [pscustomobject]@{ Fields = @(@{ Code = @{ Start = 10; Text = ' ADDIN ZOTERO_ITEM ' }; Result = @{ Start = 20; End = 26 } }) }
$doc | Add-Member ScriptMethod Range { param($from, $to) New-Range $from $to }
$changes = @()
foreach ($at in 23, 5) {
  $cursor = New-Range $at $at
  $cursor | Add-Member NoteProperty Paragraphs $paragraphs
  $data = @(Selection-Snapshot $doc $cursor $false)[0]
  [Console]::Out.WriteLine((ConvertTo-Json -InputObject @{ data = $data } -Depth 8 -Compress))
}
";
        let said = run_functions(TRY);
        let at = said.lines().map(|line| {
            let mut reply: Value = serde_json::from_str(line).unwrap();
            serde_json::from_value::<Selection>(reply["data"].take())
                .unwrap()
                .citation()
        });
        assert_eq!(at.collect::<Vec<_>>(), [Some(9), None], "{said}");
    }

    #[cfg(test)]
    #[test]
    fn the_same_word_window_can_switch_documents_before_insertion() {
        let check = r"
$doc = @{ FullName = 'C:\Invented\North\Draft.docx' }
$other = @{ FullName = 'C:\Invented\South\Draft.docx' }
$window = @{ Hwnd = 17; Document = $doc }
$word = @{ ActiveWindow = $window }
$request = @{ window = 17; documentDigest = 'cfdcb60802b584f6b1e55326ebaabf715d2c392cde6bf1f4f44b2a0f3d7f1e80' }
if (!(Test-InsertTarget $word $doc $request)) { throw 'Original document refused.' }
if (Test-InsertTarget $word $doc $request @{ Document = $other }) { throw 'Wrong range.' }
$window.Document = $other
if (Test-InsertTarget $word $other $request) { throw 'Reused handle.' }
if (Test-InsertTarget $word $doc $request) { throw 'Switched during scan.' }
$request.documentDigest = ''
if (Test-InsertTarget $word $other $request) { throw 'Empty digest.' }
$request.documentDigest = $null
if (!(Test-InsertTarget $word $other $request)) { throw 'Ordinary insertion refused.' }
[Console]::Out.Write('ok')
";
        assert_eq!(run_functions(check), "ok");
    }

    #[cfg(test)]
    fn run_functions(check: &str) -> String {
        let functions = SCRIPT.split("# One request per line").next().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("try.ps1");
        std::fs::write(&path, format!("{functions}{check}")).unwrap();
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&path)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    }
}
