//! The front Word document on this computer: Apple Events on the Mac, as
//! Zotero's Mac integration drives Word, and COM through the Windows
//! PowerShell that comes with Windows. Every value reaches the scripts as data,
//! never in their source, and a failure names Word's error number only: its
//! message can quote the document.
use super::document::{DocField, Document, Edit, Problem, Snapshot};

#[cfg(target_os = "macos")]
pub(crate) use mac::Word;
#[cfg(windows)]
pub(crate) use windows::Word;

/// A new, unguessable text for a placeholder, so it is found again by its text.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn unique() -> String {
    use std::hash::{BuildHasher, RandomState};
    let state = RandomState::new();
    format!("{:016x}{:016x}", state.hash_one(1u8), state.hash_one(2u8))
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use ibis_sources::adapter::{ChildError, ChildLimits, run_bounded_child};
    use std::path::Path;
    use std::process::Command;
    use std::time::Duration;

    const US: char = '\u{1f}';
    const RS: char = '\u{1e}';
    const SCRIPT_TIMEOUT: Duration = Duration::from_secs(30);
    const SCRIPT_STDOUT: u64 = 64 * 1024 * 1024;
    const SCRIPT_STDERR: u64 = 256 * 1024;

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

    /// Word for Mac, through `osascript`; one call per step.
    pub(crate) struct Word {
        name: Option<String>,
        expected_path: String,
    }

    impl Word {
        pub(crate) fn front(expected: Option<&Path>) -> Result<Self, Problem> {
            let expected_path = match expected {
                Some(path) if path.is_absolute() => path.to_str().ok_or(Problem::NoDocument)?.to_owned(),
                Some(_) => return Err(Problem::NoDocument),
                None => String::new(),
            };
            Ok(Self {
                name: None,
                expected_path,
            })
        }
    }

    fn osascript(source: &str, args: &[&str], kind: ScriptKind) -> Result<String, Problem> {
        let mut command = Command::new("/usr/bin/osascript");
        command.arg("-").args(args);
        run_script(command, source, SCRIPT_TIMEOUT, kind)
    }

    fn run_script(command: Command, source: &str, timeout: Duration, kind: ScriptKind) -> Result<String, Problem> {
        let output = run_bounded_child(
            command,
            source.as_bytes(),
            ChildLimits {
                time: timeout,
                stdout: SCRIPT_STDOUT,
                stderr: Some(SCRIPT_STDERR),
                memory: None,
            },
            &|| false,
        )
        .map_err(|error| match (kind, error) {
            (_, ChildError::TimedOut) | (ScriptKind::Change, _) => kind.timeout(),
            (ScriptKind::Read, _) => Problem::Word(None),
        })?;
        if output.status.success() {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            if text.ends_with('\n') {
                text.pop();
            }
            return Ok(text);
        }
        Err(problem(&String::from_utf8_lossy(&output.stderr), kind))
    }

    /// Why `osascript` failed, from the error number that ends its message.
    fn problem(errors: &str, kind: ScriptKind) -> Problem {
        let code = errors
            .trim_end()
            .strip_suffix(')')
            .and_then(|rest| rest.rsplit_once('('))
            .and_then(|(_, code)| code.parse::<i64>().ok());
        match code {
            Some(-600) => Problem::NoDocument,
            Some(-1712) => kind.timeout(),
            Some(-1743) => Problem::Automation,
            code => Problem::Word(code),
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
on checkBoundDocument(d, expectedPath)
  if expectedPath is "" then return
  set expectedAlias to ((POSIX file expectedPath) as alias) as text
  tell application "Microsoft Word" to set observedPath to full name of d
  considering case, diacriticals, hyphens, punctuation and white space
    if observedPath is not expectedPath and observedPath is not expectedAlias then error number -600
  end considering
end checkBoundDocument"#;

    // Word is not started by a read: a picker paste finds it running.
    const READ: &str = r#"
on run argv
  set expectedPath to item 1 of argv
  set unitSep to ASCII character 31
  set recordSep to ASCII character 30
  set out to ""
  if not (application "Microsoft Word" is running) then error number -600
  tell application "Microsoft Word"
    if (count of documents) is 0 then error number -600
    set d to active document
    my checkBoundDocument(d, expectedPath)
    set out to out & "D" & unitSep & (name of d) & recordSep
    repeat with i from 1 to (count of fields of d)
      set c to content of field code of field i of d
      if c contains "ZOTERO_" then
        set out to out & "F" & unitSep & "b" & i & unitSep & (start of content of field code of field i of d) & unitSep & "0" & unitSep & c & unitSep & (my shownText(content of result range of field i of d)) & recordSep
      end if
    end repeat
    repeat with j from 1 to (count of footnotes of d)
      set pos to start of content of note reference of footnote j of d
      repeat with i from 1 to (count of fields of text object of footnote j of d)
        set c to content of field code of field i of text object of footnote j of d
        if c contains "ZOTERO_" then
          set out to out & "F" & unitSep & "n" & j & "." & i & unitSep & pos & unitSep & j & unitSep & c & unitSep & (my shownText(content of result range of field i of text object of footnote j of d)) & recordSep
        end if
      end repeat
    end repeat
    repeat with j from 1 to (count of endnotes of d)
      set pos to start of content of note reference of endnote j of d
      repeat with i from 1 to (count of fields of text object of endnote j of d)
        set c to content of field code of field i of text object of endnote j of d
        if c contains "ZOTERO_" then
          set out to out & "F" & unitSep & "e" & j & "." & i & unitSep & pos & unitSep & j & unitSep & c & unitSep & (my shownText(content of result range of field i of text object of endnote j of d)) & recordSep
        end if
      end repeat
    end repeat
    repeat with i from 1 to (count of custom document properties of d)
      set p to custom document property i of d
      if name of p starts with "ZOTERO_PREF_" then set out to out & "P" & unitSep & (name of p) & unitSep & (value of p) & recordSep
    end repeat
  end tell
  return out
end run"#;

    // Word for Mac will not delete a document property (error -1708), so each
    // piece is overwritten or made, and a piece the new preferences no longer
    // need is left empty: the pieces still join to the same preferences.
    const WRITE_PREFS: &str = r#"
on run argv
  tell application "Microsoft Word"
    set d to document (item 1 of argv)
    my checkBoundDocument(d, item 2 of argv)
    set wanted to {}
    repeat with i from 3 to (count of argv) by 2
      set end of wanted to item i of argv
    end repeat
    repeat with i from 1 to (count of custom document properties of d)
      set p to custom document property i of d
      if name of p starts with "ZOTERO_PREF_" and (name of p) is not in wanted then set value of p to ""
    end repeat
    repeat with i from 3 to (count of argv) by 2
      try
        set value of custom document property (item i of argv) of d to item (i + 1) of argv
      on error
        make new custom document property at d with properties {name:item i of argv, value:item (i + 1) of argv}
      end try
    end repeat
  end tell
end run"#;

    // Word gives no usable reference to a field it has just made (Zotero says
    // the same), so the new one is found again where it was made: the first
    // field of a new footnote, or the field at the selection in the text.
    const PLACEHOLDER: &str = r#"
on run argv
  set {docName, code, inNote, expectedPath, heading} to argv
  tell application "Microsoft Word"
    if (count of documents) is 0 then error number -600
    set d to active document
    if name of d is not docName then error number -600
    my checkBoundDocument(d, expectedPath)
    if expectedPath is not "" then
      if story type of selection is not main text story then error number -600
      if selection start of selection is not selection end of selection then error number -600
    end if
    if inNote is "1" then
      set newNote to make new footnote at d
      -- A new note made this way holds the words "No Reference" (Zotero
      -- overwrites them too); its text has to start empty.
      set content of text object of newNote to ""
      make new field at text object of newNote with properties {field type:field print date}
      set j to entry_index of newNote
      set content of field code of field 1 of text object of footnote j of d to code
      return "n" & j & ".1"
    end if
    -- At the end of the selection, never over it.
    set selection start of selection to (selection end of selection)
    set p to selection start of selection
    -- A citation typed against a word or a closing mark gets a space, as in the pane.
    if p > 0 and code does not contain "ZOTERO_BIBL" then
      set prior to content of (create range d start (p - 1) end p)
      if prior is not in {" ", tab, return, linefeed, "(", "[", "{", "“", "‘", "\"", "'", "/", "–", "—", "-", character id 160} then
        type text selection text " "
        set p to selection start of selection
      end if
    end if
    if heading is not "" and code contains "ZOTERO_BIBL" then
      my titleBibliography(d, heading)
      set p to selection start of selection
    end if
    make new field at text object of selection with properties {field type:field print date}
    set lo to p - 1
    if lo < 0 then set lo to 0
    set fieldZone to create range d start (lo) end (p + 2)
    -- A field that ends at the caret lies in this range too; the new one
    -- is the first whose code starts at or after the caret.
    repeat with k from 1 to (count of fields of fieldZone)
      if (start of content of field code of field k of fieldZone) >= p then
        set i to entry_index of (field k of fieldZone)
        set content of field code of field i of d to code
        return "b" & i
      end if
    end repeat
    error number -1728
  end tell
end run

-- The bibliography's hanging indent formats its whole paragraph, so it gets a paragraph
-- of its own after the one holding the caret, under the heading the style names its list
-- by, as in the pane. A heading with that name just above stays the only one.
on titleBibliography(d, heading)
  tell application "Microsoft Word"
    set here to paragraph 1 of text object of selection
    set hereText to content of text object of here
    -- The caret on the list's own heading: the list goes in a new paragraph under it.
    set titled to (outline level of here is not outline level body text) and (my bare(hereText) = heading)
    if hereText is not in {return, linefeed, ""} then
      set selection start of selection to (end of content of text object of here) - 1
      set selection end of selection to selection start of selection
      type paragraph selection
    end if
    if titled then
      set style of paragraph 1 of text object of selection to style normal
      return
    end if
    set p to selection start of selection
    if p > 0 then
      set prior to paragraph 1 of (create range d start (p - 1) end (p - 1))
      if outline level of prior is not outline level body text then
        -- Only a heading with the list's own name counts; a last section's heading does not.
        if my bare(content of text object of prior) = heading then return
      end if
      if (content of text object of prior) is not in {return, linefeed, ""} then type paragraph selection
    end if
    set titleStart to selection start of selection
    type text selection text heading
    type paragraph selection
    set style of paragraph 1 of (create range d start titleStart end titleStart) to style heading1
    -- The list itself keeps the body's look, not the heading's.
    set style of paragraph 1 of text object of selection to style normal
  end tell
end titleBibliography

-- A paragraph's text without its closing paragraph mark.
on bare(t)
  if (length of t) > 1 and (t ends with return or t ends with linefeed) then return text 1 thru -2 of t
  if t is in {return, linefeed} then return ""
  return t
end bare"#;

    // Only the placeholder, still empty, goes: a field or note that moved into
    // its place, or that someone wrote in meanwhile, stays.
    const REMOVE: &str = r#"
on run argv
  set {docName, which, code, expectedPath} to argv
  tell application "Microsoft Word"
    set d to document docName
    my checkBoundDocument(d, expectedPath)
    if which starts with "b" then
      set i to (text 2 thru -1 of which) as integer
      if i > (count of fields of d) then return
      if content of field code of field i of d is code then delete field i of d
    else
      set AppleScript's text item delimiters to "."
      set j to (text 2 thru -1 of (text item 1 of which)) as integer
      if j > (count of footnotes of d) then return
      set holder to text object of footnote j of d
      if (count of fields of holder) is not 1 then return
      if content of field code of field 1 of holder is not code then return
      set noteText to content of holder
      set shown to content of result range of field 1 of holder
      if noteText is missing value then set noteText to ""
      if shown is missing value then set shown to ""
      if noteText is shown then delete footnote j of d
    end if
  end tell
end run"#;

    // Formatting moves the selection into the field; the caret goes back to
    // just after the citation in the text, after its note reference for a
    // note, as Zotero leaves it.
    fn caret_after(id: &str, field: &str) -> String {
        match id.chars().next() {
            Some(kind @ ('n' | 'e')) => {
                let note = id[1..].split_once('.').map_or("", |(note, _)| note);
                let story = if kind == 'n' { "footnote" } else { "endnote" };
                format!(
                    "\n      set q to end of content of note reference of {story} {note} of d\n      select (create range d start q end q)\n    end if"
                )
            }
            _ => format!(
                "\n      select (result range of {field})\n      set selection start of selection to (selection end of selection)\n    end if"
            ),
        }
    }

    fn write_edit(name: &str, expected_path: &str, edit: &Edit) -> Result<bool, Problem> {
        let field = field_ref(&edit.id).ok_or(Problem::Word(None))?;
        let caret = caret_after(&edit.id, &field);
        let source = format!(
            r#"{PLAIN}{BOUND_DOCUMENT}
on run argv
  set {{docName, expect, oldText, code, txt, spans, hanging, codeOnly, expectedPath}} to argv
  tell application "Microsoft Word"
    set d to document docName
    my checkBoundDocument(d, expectedPath)
    set nowCode to content of field code of {field}
    set nowText to my shownText(content of result range of {field})
  end tell
  considering case, diacriticals, hyphens and punctuation
    if nowCode is not expect or nowText is not oldText then return "changed"
  end considering
  tell application "Microsoft Word"
    my checkBoundDocument(d, expectedPath)
    set content of field code of {field} to code
    if codeOnly is "1" then return "written"
    set content of result range of {field} to txt
    set r to result range of {field}
    set base to start of content of r
    set italic of font object of r to false
    set bold of font object of r to false
    if hanging is "1" then
      set paragraph format left indent of paragraph format of r to 36
      set first line indent of paragraph format of r to -36
    end if
    set AppleScript's text item delimiters to ","
    set spanList to text items of spans
    set AppleScript's text item delimiters to ":"
    repeat with s in spanList
      if (length of s) > 0 then
        set {{a, b, flags}} to text items of (contents of s)
        -- Word keeps no reference to a part of a field's result, but the
        -- selection can cover one in any story, footnotes included.
        select (result range of {field})
        set selection start of selection to base + a
        set selection end of selection to base + b
        if flags contains "i" then set italic of font object of selection to true
        if flags contains "b" then set bold of font object of selection to true
        if flags contains "c" then set small caps of font object of selection to true
        if flags contains "u" then set underline of font object of selection to underline single
        if flags contains "p" then set superscript of font object of selection to true
        if flags contains "s" then set subscript of font object of selection to true
      end if
    end repeat
    if spans is not "" then{caret}
  end tell
  return "written"
end run"#
        );
        let spans = edit
            .spans
            .iter()
            .map(|(start, end, flags)| format!("{start}:{end}:{flags}"))
            .collect::<Vec<_>>()
            .join(",");
        let flag = |on: bool| if on { "1" } else { "0" };
        let answer = osascript(
            &source,
            &[
                name,
                &edit.expect,
                &edit.old_text,
                &edit.code,
                &edit.text,
                &spans,
                flag(edit.hanging),
                flag(edit.code_only),
                expected_path,
            ],
            ScriptKind::Change,
        )?;
        Ok(answer == "written")
    }

    impl Document for Word {
        fn read(&mut self) -> Result<Snapshot, Problem> {
            let mut name = String::new();
            let mut pieces = Vec::new();
            let mut fields = Vec::new();
            let reply = osascript(
                &format!("{PLAIN}{BOUND_DOCUMENT}{READ}"),
                &[&self.expected_path],
                ScriptKind::Read,
            )?;
            for record in reply.split(RS) {
                let mut parts = record.split(US);
                match parts.next() {
                    Some("D") => name = parts.next().unwrap_or_default().to_owned(),
                    Some("F") => {
                        let rest: Vec<&str> = parts.collect();
                        if let [id, at, note, code, text] = rest[..] {
                            fields.push(DocField {
                                id: id.to_owned(),
                                at: at.parse().unwrap_or_default(),
                                note: note.parse().unwrap_or_default(),
                                code: code.to_owned(),
                                text: text.to_owned(),
                            });
                        }
                    }
                    Some("P") => {
                        if let (Some(key), Some(value)) = (parts.next(), parts.next()) {
                            pieces.push((key.to_owned(), value.to_owned()));
                        }
                    }
                    _ => {}
                }
            }
            match &self.name {
                Some(first) if *first != name => return Err(Problem::Switched),
                Some(_) => {}
                None => self.name = Some(name.clone()),
            }
            Ok(Snapshot::new(name, pieces, fields))
        }

        fn placeholder(&mut self, code: &str, footnote: bool, heading: Option<&str>) -> Result<String, Problem> {
            let name = self.name.clone().ok_or(Problem::NoDocument)?;
            osascript(
                &format!("{BOUND_DOCUMENT}{PLACEHOLDER}"),
                &[
                    &name,
                    code,
                    if footnote { "1" } else { "0" },
                    &self.expected_path,
                    heading.unwrap_or(""),
                ],
                ScriptKind::Change,
            )
        }

        fn remove(&mut self, id: &str, code: &str) -> Result<(), Problem> {
            let name = self.name.clone().ok_or(Problem::NoDocument)?;
            osascript(
                &format!("{BOUND_DOCUMENT}{REMOVE}"),
                &[&name, id, code, &self.expected_path],
                ScriptKind::Change,
            )
            .map(|_| ())
        }

        fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<Vec<String>, Problem> {
            let name = self.name.clone().ok_or(Problem::NoDocument)?;
            if let Some(prefs) = prefs {
                let mut args = vec![name.as_str(), self.expected_path.as_str()];
                for (key, value) in prefs {
                    args.extend([key.as_str(), value.as_str()]);
                }
                osascript(&format!("{BOUND_DOCUMENT}{WRITE_PREFS}"), &args, ScriptKind::Change)?;
            }
            let mut changed = Vec::new();
            for edit in edits {
                if !write_edit(&name, &self.expected_path, edit)? {
                    changed.push(edit.id.clone());
                }
            }
            Ok(changed)
        }

        fn convert(&mut self, _notes: bool) -> Result<(), Problem> {
            Err(Problem::Refused("notes-change".to_owned()))
        }
    }

    #[cfg(test)]
    #[test]
    fn a_refused_apple_event_names_the_automation_setting() {
        let refused = "execution error: Not authorized to send Apple events to Microsoft Word. (-1743)\n";
        assert_eq!(problem(refused, ScriptKind::Change), Problem::Automation);
        assert!(problem(refused, ScriptKind::Change).sentence().contains("Automation"));
        assert_eq!(
            problem("execution error: No document. (-600)", ScriptKind::Read),
            Problem::NoDocument
        );
        assert_eq!(
            problem("execution error: (-50)", ScriptKind::Read),
            Problem::Word(Some(-50))
        );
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
            assert_eq!(
                problem("execution error: AppleEvent timed out. (-1712)", kind),
                expected
            );
        }
    }
}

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
    }

    impl Drop for Word {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    /// PowerShell's `-EncodedCommand`: the script as base64 of its UTF-16LE bytes.
    fn encoded(script: &str) -> String {
        const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let word = chunk
                .iter()
                .enumerate()
                .fold(0u32, |word, (index, byte)| word | u32::from(*byte) << (16 - 8 * index));
            for index in 0..4 {
                if index <= chunk.len() {
                    out.push(char::from(ALPHABET[(word >> (18 - 6 * index) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    impl Word {
        pub(crate) fn front() -> Result<Self, Problem> {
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
            })
        }

        fn ask(&mut self, action: &str, data: Value) -> Result<Value, Problem> {
            let mut request = json!({ "action": action, "pref": PREF, "placeholderText": self.placeholder });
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
            if reply["nodocument"] == true {
                return Err(Problem::NoDocument);
            }
            if reply["selection"] == true {
                return Err(Problem::Selection);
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
                })
                .collect();
            Ok(Snapshot::new(text(&data["name"]), pieces, fields))
        }

        fn placeholder(&mut self, code: &str, footnote: bool, heading: Option<&str>) -> Result<String, Problem> {
            let id = self.ask(
                "placeholder",
                json!({ "code": code, "footnote": footnote, "heading": heading }),
            )?;
            id.as_str().map(str::to_owned).ok_or(Problem::Word(None))
        }

        fn remove(&mut self, _id: &str, code: &str) -> Result<(), Problem> {
            self.ask("remove", json!({ "code": code })).map(|_| ())
        }

        fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<Vec<String>, Problem> {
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
                        "hanging": edit.hanging,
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
            let changed = self.ask("write", json!({ "pieces": pieces, "edits": edits }))?;
            Ok(list(&changed).iter().map(text).collect())
        }

        fn convert(&mut self, notes: bool) -> Result<(), Problem> {
            self.ask("convert", json!({ "notes": notes })).map(|_| ())
        }

        fn undo_step(&mut self, open: bool) {
            // Word without UndoRecord still writes; only the grouping is lost.
            let _ = self.ask(if open { "begin" } else { "end" }, json!({}));
        }
    }

    #[cfg(test)]
    #[test]
    fn powershell_takes_base64_of_utf16() {
        assert_eq!(encoded("ab"), "YQBiAA==");
        assert_eq!(encoded("é"), "6QA=");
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
}
