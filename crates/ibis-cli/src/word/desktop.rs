//! The front Word document on this computer: Apple Events on the Mac, as
//! Zotero's Mac integration drives Word, and COM through the Windows
//! PowerShell that comes with Windows. Every value reaches the scripts as data,
//! never in their source, and a failure names Word's error number only: its
//! message can quote the document.
#[cfg(any(target_os = "macos", windows))]
use super::document::{DocField, Document, Edit, Problem, Snapshot};
#[cfg(any(target_os = "macos", windows))]
use ibis_engine::{CitationPlace, MoveStep, WordInsertion, WordPlacement, WordStep, plan_word_placement};

#[cfg(any(target_os = "macos", windows))]
fn placement(at: &WordPlacement, insert: WordInsertion) -> Result<Vec<WordStep>, Problem> {
    plan_word_placement(at, insert).ok_or(Problem::NoDocument)
}

/// The space these steps put before the field.
#[cfg(any(target_os = "macos", windows))]
fn space(steps: &[WordStep]) -> String {
    let texts = steps.iter().filter_map(|step| match step {
        WordStep::InsertText { text } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[cfg(target_os = "macos")]
pub(crate) use mac::Word;
#[cfg(windows)]
pub(crate) use windows::Word;

/// A new, unguessable text for a placeholder, so it is found again by its text.
#[cfg(windows)]
fn unique() -> String {
    use std::hash::{BuildHasher, RandomState};
    let state = RandomState::new();
    format!("{:016x}{:016x}", state.hash_one(1u8), state.hash_one(2u8))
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
                if ids[0].starts_with('b') {
                    return Some((place, parts.next()?.to_owned()));
                }
                let fields = parts.next()?;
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

#[cfg(target_os = "macos")]
mod mac {
    mod apple_events;
    mod direct;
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

    /// Word for Mac.
    pub(crate) struct Word {
        name: Option<String>,
        expected_path: String,
        expected_title: String,
        /// The document's full name. Word for Mac gives its windows no number.
        file: Option<String>,
        /// A reading made while the person still chooses.
        ahead: Option<direct::Reading>,
        recording: Option<direct::Recording>,
        selection: Option<(i32, i32, WordPlacement)>,
        /// The citations a restyle would move, and what their notes said.
        moving: Vec<(CitationPlace, String)>,
        /// The space Ibis put before the new field.
        space: String,
    }

    impl Word {
        pub(crate) fn front(expected: Option<&Path>, title: Option<&str>) -> Result<Self, Problem> {
            let expected_path = match expected {
                Some(path) if path.is_absolute() => path.to_str().ok_or(Problem::NoDocument)?.to_owned(),
                Some(_) => return Err(Problem::NoDocument),
                None => String::new(),
            };
            Ok(Self {
                name: None,
                expected_path,
                expected_title: title.unwrap_or_default().into(),
                file: None,
                ahead: None,
                recording: None,
                selection: None,
                moving: Vec::new(),
                space: String::new(),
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

        /// While Track Changes is on, Word keeps a field's old code and text
        /// beside the new ones, and a citation that moved beside itself. So
        /// what Ibis rewrites is not tracked, as in Zotero. Tracking goes on
        /// again even after a script that Word stopped.
        fn untracked<T>(&self, work: impl FnOnce(&Self) -> Result<T, Problem>) -> Result<T, Problem> {
            with_tracking(self.track(None)?, |on| self.track(Some(on)).map(drop), || work(self))
        }

        /// Pass the bound name and both paths to the script.
        fn on_document(
            &self,
            time: Duration,
            source: &str,
            args: &[String],
            kind: ScriptKind,
        ) -> Result<String, Problem> {
            let name = self.name.as_deref().ok_or(Problem::NoDocument)?;
            let file = self.file.as_deref().ok_or(Problem::NoDocument)?;
            let mut all = vec![name, &self.expected_path, file];
            all.extend(args.iter().map(String::as_str));
            osascript_within(time, source, &all, kind)
        }
    }

    fn with_tracking<T>(
        tracked: bool,
        mut set: impl FnMut(bool) -> Result<(), Problem>,
        work: impl FnOnce() -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let off = if tracked { set(false) } else { Ok(()) };
        let done = off.and_then(|()| work());
        // Even a failed readback can follow a successful write.
        if tracked {
            set(true).map_err(|_| Problem::TrackingOff)?;
        } else if done.is_err() {
            // A move can temporarily track a citation that was a tracked insertion.
            let _ = set(false);
        }
        done
    }

    /// How long a script may take that changes so many citations and pieces.
    fn time_for(changes: usize) -> Duration {
        SCRIPT_TIMEOUT.saturating_add(EACH_TIME.saturating_mul(u32::try_from(changes).unwrap_or(u32::MAX)))
    }

    #[cfg(test)]
    fn osascript(source: &str, args: &[&str], kind: ScriptKind) -> Result<String, Problem> {
        osascript_within(SCRIPT_TIMEOUT, source, args, kind)
    }

    fn osascript_within(time: Duration, source: &str, args: &[&str], kind: ScriptKind) -> Result<String, Problem> {
        let mut command = Command::new("/usr/bin/osascript");
        command.arg("-").args(args);
        run_script(command, source, time, kind)
    }

    /// The answer of a script, which always returns text. Its end is marked,
    /// because a slow network drive can keep `osascript` from ending for many
    /// seconds after it has answered, on a Mac that has one mounted.
    fn run_script(command: Command, source: &str, timeout: Duration, kind: ScriptKind) -> Result<String, Problem> {
        use std::io::Read;
        let failed = match kind {
            ScriptKind::Read => Problem::Word(None),
            ScriptKind::Change => Problem::ChangeUnconfirmed,
        };
        let mut nonce = [0; 16];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut nonce))
            .map_err(|_| failed.clone())?;
        let marker = format!("IBIS-{:032x}", u128::from_ne_bytes(nonce));
        let handler = source
            .replacen("on run argv", "on ibisAction(argv)", 1)
            .replacen("end run", "end ibisAction", 1);
        let script = format!(
            r#"{handler}
on run argv
  try
    set ibisText to my ibisAction(argv)
    return "ok:" & ibisText & "{marker}"
  on error number errorNumber
    return "error:" & (errorNumber as text) & "{marker}"
  end try
end run
"#
        );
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
            9003 => Problem::ChangeUnconfirmed,
            -1712 => kind.timeout(),
            -1743 => Problem::Automation,
            code => Problem::Word(Some(code)),
        }
    }

    /// A field by its id in AppleScript, in the document `d`.
    fn field_ref(id: &str) -> Option<String> {
        if let Some(index) = id.strip_prefix('b').filter(|index| index.parse::<u32>().is_ok()) {
            return Some(format!("field {index} of d"));
        }
        let kind = match id.chars().next()? {
            'n' => "footnote",
            'e' => "endnote",
            _ => return None,
        };
        let (note, index) = id[1..].split_once('.')?;
        note.parse::<u32>().ok()?;
        index.parse::<u32>().ok()?;
        Some(format!("field {index} of text object of {kind} {note} of d"))
    }

    // An empty range's content is missing value in Word; it is read as "".
    const PLAIN: &str = r#"
on shownText(v)
  if v is missing value then return ""
  return v
end shownText"#;

    const BOUND_DOCUMENT: &str = r#"
on requireSame(actual, wanted, failureNumber)
  considering case, diacriticals, hyphens, punctuation and white space
    if actual is not wanted then error number failureNumber
  end considering
end requireSame

property boundFile : missing value
on checkFront(d)
  tell application "Microsoft Word"
    my requireSame(full name of d as text, my boundFile, -2700)
    my requireSame(full name of active document as text, my boundFile, -2700)
  end tell
end checkFront

on checkBoundDocument(d, docName, expectedPath, expectedFile)
  set my boundFile to expectedFile
  tell application "Microsoft Word"
    my requireSame(name of d, docName, -128)
    set observedPath to full name of d as text
  end tell
  my requireSame(observedPath, expectedFile, -128)
  considering case, diacriticals, hyphens, punctuation and white space
    if expectedPath is "" or observedPath is expectedPath then return
    set expectedAlias to ((POSIX file expectedPath) as alias) as text
    if observedPath is not expectedAlias then error number -600
  end considering
end checkBoundDocument"#;

    // Whether one tracked change holds a whole range: a deletion, or an
    // insertion. Moved text is deleted in one place and inserted in another.
    const TRACKED_AS: &str = r#"
on trackedAs(r, lo, hi, asDeleted)
  try
    tell application "Microsoft Word"
      repeat with k from 1 to (count of revisions of r)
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
end trackedAs"#;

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

    // Only AutoTextList gives the new field an empty, writable result.
    const INSERT_FIELD: &str = r#"
on insertField(d, code, p, inNote)
  tell application "Microsoft Word"
    set bodyFields to count of fields of d
    if inNote then
      set noteCount to count of footnotes of d
      set leftCount to count of footnotes of (create range d start 0 end p)
      -- After a stray click, either neighbour could be at p.
      set adjacent to {}
      repeat with k from leftCount to (leftCount + 1)
        if k > 0 and k <= noteCount then
          set prior to footnote k of d
          set atMark to start of content of note reference of prior
          if atMark is p or atMark is (p - 1) then set end of adjacent to my shownText(content of text object of prior)
        end if
      end repeat
      set pointRange to create range d start p end p
      select pointRange
      set sel to selection of active window of d
      if story type of sel is not main text story or selection start of sel is not p or selection end of sel is not p then error number -2700
      my checkFront(d)
      make new footnote at pointRange
      set j to count of footnotes of (create range d start 0 end (p + 1))
      if (count of footnotes of d) is not (noteCount + 1) or j is not (leftCount + 1) then error number -2700
      if (start of content of note reference of footnote j of d) is not p then error number -2700
      -- Collapsing the note would send the field into the main text.
      set pointRange to text object of footnote j of d
      if (count of fields of pointRange) is not 0 or my shownText(content of pointRange) is in adjacent then error number -2700
    else
      set pointRange to create range d start p end p
      if (start of content of pointRange) is not p or (end of content of pointRange) is not p then error number -2700
    end if
    create new field text range pointRange field type field auto text list field text "" without preserve formatting
    if inNote then
      if (count of fields of d) is not bodyFields then error number -2700
      set holder to text object of footnote j of d
      if (start of content of note reference of footnote j of d) is not p or (count of fields of holder) is not 1 then error number -2700
      set made to field 1 of holder
      set placed to "n" & j & ".1"
    else
      if (count of fields of d) is not (bodyFields + 1) then error number -2700
      set fieldZone to create range d start p end (end of content of text object of d)
      if (start of content of field code of field 1 of fieldZone) is not (p + 1) then error number -2700
      set i to entry_index of field 1 of fieldZone
      set made to field i of d
      if (start of content of field code of made) is not (p + 1) then error number -2700
      set placed to "b" & i
    end if
    if field type of made is not field auto text list then error number 9003
    my requireSame(my shownText(content of result range of made), "", 9003)
    my requireSame(content of field code of made, " AUTOTEXTLIST  ", 9003)
    set content of field code of made to code
    if field type of made is not field addin then error number 9003
    my requireSame(content of field code of made, code, 9003)
    my requireSame(my shownText(content of result range of made), "", 9003)
  end tell
  return placed
end insertField"#;

    /// The document a change was planned for, still in front and editable.
    const EDITABLE: &str = r#"
on editableDocument(argv)
  set {docName, expectedPath, expectedFile} to items 1 thru 3 of argv
  tell application "Microsoft Word"
    if (count of documents) is 0 then error number -600
    set d to document docName
    my checkBoundDocument(d, docName, expectedPath, expectedFile)
    my checkFront(d)
    if read only of d or protection type of d is not no document protection then error number 9002
    return d
  end tell
end editableDocument

on noteOf(d, kind, j)
  tell application "Microsoft Word"
    if kind is "n" then return footnote (j as integer) of d
    return endnote (j as integer) of d
  end tell
end noteOf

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
        set code to content of field code of field (n as integer) of d
        set p to (start of content of field code of field (n as integer) of d) - 1
        set noteFacts to unitSep & code
      else
        set holder to my noteOf(d, noteKind, n)
        set p to start of content of note reference of holder
        set body to text object of holder
        set noteFacts to unitSep & (count of fields of body) & unitSep & ((count of inline shapes of body) + (count of tables of body)) & unitSep & (my shownText(content of body)) & unitSep & (my noteState(holder))
        set AppleScript's text item delimiters to ","
        set leavingFields to text items of leaving
        repeat with k in leavingFields
          set noteFacts to noteFacts & unitSep & (my shownText(content of result range of field (k as integer) of body))
        end repeat
      end if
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

on trackInsertion(d, shouldTrack)
  my checkFront(d)
  tell application "Microsoft Word" to set track revisions of d to shouldTrack
end trackInsertion

on moveToNote(d, n, gapText, said)
  tell application "Microsoft Word"
    set code to content of field code of field n of d
    my requireSame(code, said, -128)
    set shown to my shownText(content of result range of field n of d)
    set p to (start of content of field code of field n of d) - 1
    set q to (end of content of result range of field n of d) + 1
    -- One that is a tracked insertion stays one: with a new mark untracked,
    -- rejecting the insertion would leave an empty note behind.
    set inserted to my trackedAs(create range d start p end q, p, q, false)
    if inserted then my trackInsertion(d, true)
    set placed to my insertField(d, code, q, true)
    set AppleScript's text item delimiters to "."
    set j to (text 2 thru -1 of (text item 1 of placed)) as integer
    my showAs(result range of field 1 of text object of footnote j of d, result range of field n of d, shown)
    if inserted then my trackInsertion(d, false)
    -- Where it is now: words typed before it meanwhile have moved it.
    my requireSame(my shownText(content of result range of field 1 of text object of footnote j of d), shown, 9003)
    my requireSame(content of field code of field n of d, said, -2700)
    my requireSame(my shownText(content of result range of field n of d), shown, -2700)
    set p to (start of content of field code of field n of d) - 1
    delete field n of d
    if gapText is not "" and p is not less than (length of gapText) then
      -- Word has no content for a range kept in a variable once the note is made.
      if content of (create range d start (p - (length of gapText)) end p) is gapText then
        set content of (create range d start (p - (length of gapText)) end p) to ""
      end if
    end if
  end tell
end moveToNote

-- A citation the person edited keeps its look where it moves.
on showAs(target, source, shown)
  tell application "Microsoft Word"
    try
      set formatted text of target to formatted text of source
    on error
      set content of target to shown
    end try
  end tell
end showAs

on moveToText(d, kind, j, said, citations)
  tell application "Microsoft Word"
    set holder to my noteOf(d, kind, j)
    my requireSame(my noteState(holder), said, -128)
    set begun to start of content of note reference of holder
    set inserted to my trackedAs(note reference of holder, begun, begun + 1, false)
    if inserted then my trackInsertion(d, true)
    repeat with i from 1 to (count of citations) by 2
      set gapText to item i of citations
      set n to (item (i + 1) of citations) as integer
      set code to content of field code of field n of text object of holder
      set shown to my shownText(content of result range of field n of text object of holder)
      -- The mark moves on with each citation put in front of it.
      set p to start of content of note reference of holder
      my checkFront(d)
      select (create range d start p end p)
      if gapText is not "" then
        insert text gapText at (create range d start p end p)
        set p to p + (length of gapText)
        if (start of content of note reference of my noteOf(d, kind, j)) is not p then error number -2700
      end if
      set placed to my insertField(d, code, p, false)
      set movedIndex to (text 2 thru -1 of placed) as integer
      set holder to my noteOf(d, kind, j)
      my showAs(result range of field movedIndex of d, result range of field n of text object of holder, shown)
      set holder to my noteOf(d, kind, j)
      my requireSame(my shownText(content of result range of field movedIndex of d), shown, 9003)
      if (start of content of note reference of holder) is not ((end of content of result range of field movedIndex of d) + 1) then error number -2700
    end repeat
    if inserted then my trackInsertion(d, false)
    set p to start of content of note reference of holder
    -- Text put beside a mark can take on its raised look.
    set superscript of font object of (create range d start begun end p) to false
    select (create range d start p end p)
    set holder to my noteOf(d, kind, j)
    if (start of content of note reference of holder) is not p then error number -2700
    -- Words added to the note meanwhile stay, and the person hears of it.
    try
      my requireSame(my noteState(holder), said, -128)
    on error
      error number -2700
    end try
    delete holder
  end tell
end moveToText"#;

    // Only the placeholder, still empty, goes: a field or note that moved into
    // its place, or that someone wrote in meanwhile, stays.
    const REMOVE: &str = r#"
on run argv
  set {docName, expectedPath, expectedFile, which, code, gapText} to argv
  tell application "Microsoft Word"
    set d to document docName
    my checkBoundDocument(d, docName, expectedPath, expectedFile)
    if which starts with "b" then
      set i to (text 2 thru -1 of which) as integer
      if i > (count of fields of d) then return ""
      set shown to content of result range of field i of d
      if shown is missing value then set shown to ""
      my requireSame(content of field code of field i of d, code, -128)
      if shown is "" then
        set p to (start of content of field code of field i of d) - 1
        delete field i of d
        if gapText is not "" and p is not less than (length of gapText) then
          if content of (create range d start (p - (length of gapText)) end p) is gapText then
            set content of (create range d start (p - (length of gapText)) end p) to ""
          end if
        end if
      end if
    else
      set AppleScript's text item delimiters to "."
      set j to (text 2 thru -1 of (text item 1 of which)) as integer
      if j > (count of footnotes of d) then return ""
      set holder to text object of footnote j of d
      if (count of fields of holder) is not 1 then return ""
      my requireSame(content of field code of field 1 of holder, code, -128)
      set noteText to content of holder
      set shown to content of result range of field 1 of holder
      if noteText is missing value then set noteText to ""
      if shown is missing value then set shown to ""
      if noteText is shown and shown is "" then delete footnote j of d
    end if
  end tell
  return ""
end run"#;

    // Formatting moves the selection into the field; the caret goes to
    // just after the citation in the text, after its note reference for a
    // note, as Zotero leaves it. The field's own end mark follows its result:
    // words typed before that mark would become part of the citation.
    fn caret_after(id: &str, field: &str) -> String {
        match id.chars().next() {
            Some(kind @ ('n' | 'e')) => {
                let note = id[1..].split_once('.').map_or("", |(note, _)| note);
                let story = if kind == 'n' { "footnote" } else { "endnote" };
                format!(
                    "\n      set q to end of content of note reference of {story} {note} of d\n      select (create range d start q end q)"
                )
            }
            _ => format!(
                "\n      set q to (end of content of result range of {field}) + 1\n      select (create range d start q end q)"
            ),
        }
    }

    /// Formatting other citations or the bibliography takes the selection with
    /// it, so at the end the caret goes back behind the new one. Without any,
    /// the caret stays, and with it a person who already types on.
    fn caret_behind_new<'a>(edits: impl Iterator<Item = (&'a str, &'a str, bool)>) -> Result<String, Problem> {
        let (new, others): (Vec<_>, Vec<_>) = edits.partition(|(_, expect, _)| expect.trim_end().ends_with(" {}"));
        let Some((new, ..)) = new.first().filter(|_| others.iter().any(|(.., formatted)| *formatted)) else {
            return Ok(String::new());
        };
        let caret = caret_after(new, &field_ref(new).ok_or(Problem::Word(None))?);
        Ok(format!(
            "  tell application \"Microsoft Word\"\n    try{caret}\n    end try\n  end tell\n"
        ))
    }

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

    fn edit_handler(index: usize, id: &str, read_back: bool) -> Result<String, Problem> {
        let field = field_ref(id).ok_or(Problem::Word(None))?;
        let verify = if read_back {
            format!("    my requireSame(my shownText(content of result range of {field}), txt, 9003)\n")
        } else {
            String::new()
        };
        let caret = caret_after(id, &field);
        Ok(format!(
            r#"
on checkField{index}(d, expect, oldText)
  tell application "Microsoft Word"
    try
      set nowCode to content of field code of {field}
      set nowText to my shownText(content of result range of {field})
    on error number -1728
      error number -128
    end try
  end tell
  my requireSame(nowCode, expect, -128)
  my requireSame(nowText, oldText, -128)
end checkField{index}

on writeField{index}(d, args)
  set {{expect, oldText, code, txt, spans, leftIndent, firstLineIndent, codeOnly}} to args
  tell application "Microsoft Word"
    if codeOnly is "1" then
      set content of field code of {field} to code
      return
    end if
    if expect ends with " {{}}" or expect ends with " {{}} " then
      -- A new citation is never seen without its reference.
      set content of field code of {field} to code
      set content of result range of {field} to txt
    else
      -- Undo takes back one of these at a time, the last first: once the old
      -- text shows again, its code must be back too.
      set content of result range of {field} to txt
      try
        set content of field code of {field} to code
      on error whyNot number whyNumber
        -- Only Ibis's own text goes back, never words typed meanwhile.
        if (content of result range of {field}) is txt then set content of result range of {field} to oldText
        error whyNot number whyNumber
      end try
    end if
{verify}    set r to result range of {field}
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
        set {{a, b, flags}} to text items of (contents of s)
        -- Word keeps no reference to a part of a field's result, but the
        -- selection can cover one in any story, footnotes included.
        my checkFront(d)
        select (result range of {field})
        set selection start of selection of active window of d to base + a
        set selection end of selection of active window of d to base + b
        if flags contains "i" then set italic of font object of selection of active window of d to true
        if flags contains "b" then set bold of font object of selection of active window of d to true
        if flags contains "c" then set small caps of font object of selection of active window of d to true
        if flags contains "u" then set underline of font object of selection of active window of d to underline single
        if flags contains "p" then set superscript of font object of selection of active window of d to true
        if flags contains "s" then set subscript of font object of selection of active window of d to true
      end if
    end repeat
    if spans is not "" then{caret}
    end if
  end tell
end writeField{index}"#
        ))
    }

    fn edit_arguments(edit: &Edit) -> [String; 8] {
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
            flag(edit.code_only).into(),
        ]
    }

    impl Document for Word {
        fn read(&mut self) -> Result<Snapshot, Problem> {
            self.snapshot()
        }

        fn capture_placement(&mut self, bibliography: bool) -> Result<(), Problem> {
            self.place(bibliography)
        }

        fn placeholder(&mut self, insert: WordInsertion) -> Result<String, Problem> {
            self.check_foreground()?;
            let (start, end, at) = self.selection.take().ok_or(Problem::Changed)?;
            let steps = placement(&at, insert)?;
            self.space = space(&steps);
            self.apply(start, end, steps)
        }

        fn shown(&self) -> Option<&str> {
            Some("")
        }

        fn remove(&mut self, id: &str, code: &str) -> Result<(), Problem> {
            self.untracked(|word| {
                word.on_document(
                    SCRIPT_TIMEOUT,
                    &format!("{BOUND_DOCUMENT}{REMOVE}"),
                    &[id.into(), code.into(), word.space.clone()],
                    ScriptKind::Change,
                )
                .map(drop)
            })
        }

        fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem> {
            use std::fmt::Write as _;

            let marked = self.start_style()?;
            // The place is taken: the person may go to another app meanwhile.
            let name = self.name.as_deref().ok_or(Problem::NoDocument)?;
            let file = self.file.as_deref().ok_or(Problem::NoDocument)?;
            let pieces = prefs.unwrap_or_default();
            let mut args = vec![
                name.to_owned(),
                self.expected_path.clone(),
                file.to_owned(),
                (pieces.len() * 2).to_string(),
            ];
            for (key, value) in pieces {
                args.extend([key.clone(), value.clone()]);
            }
            let mut source = format!("{PLAIN}{BOUND_DOCUMENT}{WRITE_PREFS}{}", font_handler()?);
            let mut checks = String::new();
            let mut calls = String::new();
            for (index, edit) in edits.iter().enumerate() {
                let first = args.len() + 1;
                let mut arguments = edit_arguments(edit);
                if marked.as_ref() == Some(&edit.id) {
                    arguments[0].push(' ');
                }
                args.extend(arguments);
                // A picker restyle already reads the whole paper after writing.
                let deferred = edits.len() > 1 && !edit.old_text.is_empty() && !edit.code_only;
                let batch = self.recording.as_mut().filter(|_| deferred);
                source.push_str(&edit_handler(index, &edit.id, batch.is_none())?);
                if let Some(recording) = batch {
                    recording.pending.insert(edit.id.clone(), edit.text.clone());
                }
                // Argument offsets and the edit number are generated here; the
                // document's text and field code travel only as arguments.
                writeln!(
                    checks,
                    "  my checkField{index}(d, item {first} of argv, item {} of argv)",
                    first + 1
                )
                .map_err(|_| Problem::Engine)?;
                writeln!(
                    calls,
                    "  my writeField{index}(d, items {first} thru {} of argv)",
                    args.len()
                )
                .map_err(|_| Problem::Engine)?;
            }
            source.push_str("\non applyFields(d, argv)\n");
            source.push_str(&checks);
            source.push_str(&calls);
            source.push_str(&caret_behind_new(
                edits
                    .iter()
                    .map(|edit| (edit.id.as_str(), edit.expect.as_str(), !edit.spans.is_empty())),
            )?);
            source.push_str(
                r#"
end applyFields

on run argv
  set argsFile to POSIX file (item 1 of argv)
  set body to read argsFile as «class utf8»
  set AppleScript's text item delimiters to ASCII character 0
  set argv to text items of body
  set {docName, expectedPath, expectedFile, prefCount} to items 1 thru 4 of argv
  tell application "Microsoft Word"
    set d to document docName
    my checkBoundDocument(d, docName, expectedPath, expectedFile)
    my checkFront(d)
  end tell
  my applyFields(d, argv)
  -- Last, because Undo does not bring the preferences back.
  if (prefCount as integer) > 0 then my writePreferences(d, items 5 thru ((prefCount as integer) + 4) of argv)
  return ""
end run"#,
            );
            // Larger bibliographies can exceed the system's argv limit.
            use std::io::Write as _;
            if args.iter().any(|arg| arg.contains('\0')) {
                return Err(Problem::Changed);
            }
            let mut input = tempfile::NamedTempFile::new().map_err(|_| Problem::Engine)?;
            input
                .write_all(args.join("\0").as_bytes())
                .map_err(|_| Problem::Engine)?;
            let path = input.path().to_str().ok_or(Problem::Engine)?;
            let time = time_for(edits.iter().map(|edit| 1 + edit.spans.len()).sum());
            self.untracked(|_| osascript_within(time, &source, &[path], ScriptKind::Change))
                .map(drop)
        }

        fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem> {
            self.check_foreground()?;
            self.moving.clear();
            for ids in moves::by_place(notes, ids).chunks(moves::AT_ONCE) {
                let mut args = vec![moves::UNIT.to_owned(), moves::RECORD.to_owned()];
                args.extend(ids.iter().flat_map(|ids| moves::asked(ids)));
                let reply = self.on_document(
                    SCRIPT_TIMEOUT,
                    &format!("{PLAIN}{BOUND_DOCUMENT}{EDITABLE}{PLACES}"),
                    &args,
                    ScriptKind::Read,
                )?;
                self.moving
                    .extend(moves::measured(ids, &reply).ok_or(Problem::Changed)?);
            }
            Ok(self.moving.iter().map(|(place, _)| place.clone()).collect())
        }

        fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem> {
            self.start_style()?;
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
                            &format!("{PLAIN}{BOUND_DOCUMENT}{EDITABLE}{TRACKED_AS}{CONVERT}{INSERT_FIELD}"),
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

    #[test]
    fn a_failed_tracking_readback_still_needs_confirmed_restoration() {
        for restored in [true, false] {
            let mut calls = Vec::new();
            let failed = Problem::Word(Some(-1728));
            let result = with_tracking(
                true,
                |on| {
                    calls.push(on);
                    if on && restored { Ok(()) } else { Err(failed.clone()) }
                },
                || Ok(()),
            );
            assert_eq!(calls, [false, true]);
            assert_eq!(result, Err(if restored { failed } else { Problem::TrackingOff }));
        }
    }

    #[test]
    fn undo_leaves_an_empty_field_in_body_and_notes() {
        let (created, set) = INSERT_FIELD
            .split_once("set content of field code of made to code")
            .unwrap();
        assert!(created.contains(r#"field type field auto text list field text "" without preserve formatting"#));
        assert!(created.contains(r#"my requireSame(content of field code of made, " AUTOTEXTLIST  ", 9003)"#));
        assert!(set.contains("my requireSame(content of field code of made, code, 9003)"));
        assert_eq!(Word::front(None, None).unwrap().shown(), Some(""));
        assert_eq!(REMOVE.matches(r#"shown is """#).count(), 2);
    }

    #[test]
    fn a_missing_result_cannot_confirm_a_fill() {
        let (check, _) = BOUND_DOCUMENT.split_once("property boundFile").unwrap();
        let handler = edit_handler(0, "n1.1", true).unwrap();
        let verify = handler.lines().find(|line| line.ends_with(", txt, 9003)")).unwrap();
        assert!(!edit_handler(0, "n1.1", false).unwrap().contains(verify));
        let missing = verify.replace(
            "content of result range of field 1 of text object of footnote 1 of d",
            "missing value",
        );
        let script =
            format!("{PLAIN}{check}\non run argv\n set txt to item 1 of argv\n{missing}\n return \"\"\nend run");
        assert_eq!(
            osascript(&script, &["SHOWN"], ScriptKind::Change),
            Err(Problem::ChangeUnconfirmed)
        );
        assert_eq!(osascript(&script, &[""], ScriptKind::Change), Ok(String::new()));
    }

    #[test]
    fn apple_script_checks_the_bound_name_strictly() {
        let (check, _) = BOUND_DOCUMENT.split_once("property boundFile").unwrap();
        let script = format!(
            "{check}\non run argv\n  my requireSame(item 1 of argv, item 2 of argv, -128)\n  return \"\"\nend run"
        );
        for (expected, actual) in [("Disk:Papers:Draft.docx", "Disk:papers:Draft.docx"), ("a b", "ab")] {
            assert_eq!(
                osascript(&script, &[expected, actual], ScriptKind::Read),
                Err(Problem::Changed)
            );
        }
    }

    #[test]
    fn word_puts_the_field_in_the_whole_new_note() {
        let (before, after) = INSERT_FIELD
            .split_once("create new field text range pointRange")
            .unwrap();
        let (_, made) = before.split_once("select pointRange").unwrap();
        let (_, checked) = made.split_once("make new footnote at pointRange").unwrap();
        assert!(checked.contains("count of footnotes of (create range d start 0 end (p + 1))"));
        assert!(checked.contains("set pointRange to text object of footnote j of d"));
        assert!(!checked.contains("entry_index") && !checked.contains("collapse range"));
        assert!(after.contains("(count of fields of d) is not bodyFields"));
    }

    #[cfg(test)]
    #[test]
    fn insertion_only_claims_the_field_at_the_caret() {
        assert!(INSERT_FIELD.contains("start of content of field code of field 1 of fieldZone) is not (p + 1)"));
        assert!(INSERT_FIELD.contains("start of content of field code of made) is not (p + 1)"));
        assert!(!CONVERT.contains("selection"));
        let handler = edit_handler(0, "n1.1", true).unwrap();
        assert!(!handler.contains("of selection to"));
        assert!(handler.contains("font object of selection of active window of d"));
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
            ("9003", Problem::ChangeUnconfirmed),
        ] {
            assert_eq!(osascript(script, &["", number], ScriptKind::Change), Err(expected));
        }
    }

    #[cfg(test)]
    #[test]
    fn a_field_reads_the_font_once_and_only_spans_need_the_range_start() {
        let field = edit_handler(0, "b16", true).ok().unwrap();
        assert_eq!(field.matches("my resetFont(r)").count(), 1);
        assert!(!field.contains("font object of r"));
        assert_eq!(field.matches("start of content of r").count(), 1);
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
    fn the_cursor_leaves_the_field_after_a_formatted_citation() {
        let caret = caret_after("b16", "field 16 of d");
        assert!(
            caret.contains("set q to (end of content of result range of field 16 of d) + 1"),
            "{caret}"
        );
        assert!(caret.contains("select (create range d start q end q)"), "{caret}");
    }

    #[cfg(test)]
    #[test]
    fn a_reformatted_bibliography_does_not_keep_the_cursor_from_a_new_citation() {
        let new = ("b2", super::super::document::PLACEHOLDER, true);
        let bibliography = |formatted| ("b9", " ADDIN ZOTERO_BIBL CSL_BIBLIOGRAPHY ", formatted);
        let caret = |edits: &[_]| caret_behind_new(edits.iter().copied()).ok().unwrap();
        let behind = caret(&[bibliography(true), new]);
        assert!(
            behind.contains(&caret_after("b2", &field_ref("b2").unwrap())),
            "{behind}"
        );
        assert_eq!(caret(&[bibliography(false), new]), "");
        assert_eq!(caret(&[bibliography(true)]), "");
    }

    #[cfg(test)]
    #[test]
    fn a_hung_word_script_returns_a_timeout() {
        for (kind, expected) in [
            (ScriptKind::Read, Problem::ReadTimedOut),
            (ScriptKind::Change, Problem::ChangeUnconfirmed),
        ] {
            let mut command = Command::new("/bin/sleep");
            command.arg("2");
            let result = run_script(command, "", Duration::from_millis(100), kind);
            assert_eq!(result, Err(expected.clone()));
            assert_eq!(problem(-1712, kind), expected);
        }
    }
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
    use super::super::document::PREF;
    use super::*;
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
        placeholder: String,
        /// The space Ibis put before the new field.
        space: String,
        placement: Option<WordPlacement>,
        window: Option<i32>,
    }

    impl Drop for Word {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Word {
        pub(crate) fn front(window: Option<i32>) -> Result<Self, Problem> {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let root = std::env::var_os("SystemRoot")
                .map(std::path::PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
            let mut child = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
                .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded(LOADER)])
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
                placeholder: unique(),
                space: String::new(),
                placement: None,
                window,
            })
        }

        fn ask(&mut self, action: &str, data: Value) -> Result<Value, Problem> {
            let mut request = json!({
                "action": action, "pref": PREF, "placeholderText": self.placeholder, "window": self.window,
            });
            if let (Some(request), Value::Object(data)) = (request.as_object_mut(), data) {
                request.extend(data);
            }
            writeln!(self.input, "{request}")
                .and_then(|()| self.input.flush())
                .map_err(|_| Problem::Word(None))?;
            let mut line = String::new();
            self.output
                .read_line(&mut line)
                .ok()
                .filter(|read| *read > 0)
                .ok_or(Problem::Word(None))?;
            let mut reply: Value =
                serde_json::from_str(line.trim_start_matches('\u{feff}')).map_err(|_| Problem::Word(None))?;
            // Every answer is an object; anything else is stray script output, not an answer.
            if !reply.is_object() {
                return Err(Problem::Word(None));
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
            if let Some(error) = reply.get("error") {
                // Word is not running: MK_E_UNAVAILABLE.
                return Err(match error.as_i64() {
                    Some(-2147221021) => Problem::NoDocument,
                    code => Problem::Word(code),
                });
            }
            Ok(reply["data"].take())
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
                    note: field["note"]
                        .as_u64()
                        .and_then(|note| u32::try_from(note).ok())
                        .unwrap_or_default(),
                    code: text(&field["code"]),
                    text: text(&field["text"]),
                    fixed: false,
                    held: field["held"].as_bool().unwrap_or_default(),
                })
                .collect();
            Ok(Snapshot {
                notes: data["notes"].as_u64().unwrap_or_default() as usize,
                tracked: data["tracked"].as_bool().unwrap_or_default(),
                ..Snapshot::new(text(&data["name"]), pieces, fields)
            })
        }

        fn capture_placement(&mut self, bibliography: bool) -> Result<(), Problem> {
            let data = self.ask("placement", json!({ "outline": bibliography }))?;
            self.placement = Some(serde_json::from_value(data).map_err(|_| Problem::Word(None))?);
            Ok(())
        }

        fn placeholder(&mut self, insert: WordInsertion) -> Result<String, Problem> {
            let at = self.placement.take().ok_or(Problem::NoDocument)?;
            let steps = placement(&at, insert)?;
            self.space = space(&steps);
            let id = self
                .ask("placeholder", json!({ "steps": steps }))
                .map_err(|problem| match problem {
                    Problem::Word(_) => Problem::ChangeUnconfirmed,
                    problem => problem,
                })?;
            id.as_str().map(str::to_owned).ok_or(Problem::ChangeUnconfirmed)
        }

        fn shown(&self) -> Option<&str> {
            Some(&self.placeholder)
        }

        fn remove(&mut self, _id: &str, code: &str) -> Result<(), Problem> {
            self.ask("remove", json!({ "code": code, "space": self.space }))
                .map(|_| ())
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
                    })
                })
                .collect();
            let pieces = prefs.map(|prefs| {
                prefs
                    .iter()
                    .map(|(name, value)| json!([name, value]))
                    .collect::<Vec<_>>()
            });
            self.ask("write", json!({ "pieces": pieces, "edits": edits }))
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

        fn undo_step(&mut self, open: bool) {
            // Word without UndoRecord still writes; only the grouping is lost.
            let _ = self.ask(if open { "begin" } else { "end" }, json!({}));
        }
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
$doc = [pscustomobject]@{ TrackRevisions = $true }
try { Without-Tracking $doc { $script:during = $doc.TrackRevisions; throw 'stopped' } } catch { $said += [string]$_ }
[Console]::Out.Write(($said + $during + $doc.TrackRevisions) -join ' ')
";
        let functions = SCRIPT.split("# One request per line").next().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("try.ps1");
        std::fs::write(&path, format!("{functions}{TRY}")).unwrap();
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&path)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "b2True b3True b4False stopped False True",
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
