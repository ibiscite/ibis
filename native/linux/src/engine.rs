//! The shell's subset of the existing framed picker stream.
use ibis_core::contract::picker::{PickerActionId, PickerNoticeSurface};
use ibis_core::contract::settings::{
    Preference, PreferenceValue, Preferences, SettingsChangeRequest, SettingsFile, SettingsKey, SettingsLibrary,
    SettingsReadRequest,
};
use ibis_core::contract::{ItemRef, Message};
use ibis_engine::{PickerMethod, catalogue, protocol};
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::io::{self, BufReader};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Process(Child);

impl Process {
    pub fn start() -> io::Result<(Self, Stream)> {
        let binary = std::env::current_exe()?.with_file_name("ibis");
        let mut command = Command::new(binary);
        command
            .arg("__picker_stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if cfg!(feature = "nightly") {
            command.arg("--nightly");
        }
        let mut child = Process(command.spawn()?);
        let input = child.0.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let output = BufReader::new(child.0.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?);
        Ok((child, Stream { input, output, id: 0 }))
    }
    pub fn close(mut self) {
        self.stop();
        std::thread::spawn(move || {
            let _ = self.0.wait();
        });
    }

    fn stop(&mut self) {
        // Ibis handles SIGTERM by stopping and reaping its parser children.
        if let Ok(None) = self.0.try_wait()
            && let Some(pid) = rustix::process::Pid::from_raw(self.0.id() as i32)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
        let _ = self.0.wait();
    }
}

pub struct Stream {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    id: u64,
}

pub enum Turn {
    Open(Option<String>),
    ReadSettings,
    SetPreference(Preference, PreferenceValue),
    SetKey(PickerActionId, Option<String>),
    OpenSettingsFile,
    ResetSettings,
    ChooseLibrary(String),
    Search(String),
    Move(i32),
    Highlight(ItemRef),
    UseFormat(String),
    Copy(Preview, String),
}

pub enum Reply {
    Opened(Opened, Option<Box<SettingsState>>),
    Settings(SettingsState),
    /// The settings file is there for its editor.
    SettingsFile(SettingsState),
    State(State),
    Copy(String),
}

#[derive(Deserialize)]
pub struct SettingsState {
    pub preferences: Preferences,
    pub libraries: Vec<SettingsLibrary>,
    pub library_extensions: Vec<String>,
    pub keys: Vec<SettingsKey>,
    pub key_refusal: Option<String>,
    pub file: SettingsFile,
}

#[derive(Deserialize)]
pub struct Opened {
    pub library_extensions: Vec<String>,
    pub formats: Vec<Format>,
    paste_enabled: bool,
    pub libraries: Vec<OpenedLibrary>,
    pub state: State,
}

#[derive(Deserialize)]
pub struct OpenedLibrary {
    pub condition: String,
}

#[derive(Deserialize)]
pub struct State {
    pub format: Option<String>,
    pub query: String,
    pub sections: Vec<Section>,
    pub highlight: Option<ItemRef>,
    pub preview: Option<Preview>,
    pub notice: Option<Status>,
    pub screen: Screen,
}

#[derive(Deserialize)]
pub struct Screen {
    actions: Vec<Action>,
    empty: Option<Empty>,
    pub format_name: String,
    pub format_context: Option<String>,
    pub format_accessibility_label: String,
}

impl Screen {
    pub fn action(&self, id: &str) -> Option<&Action> {
        self.actions.iter().find(|action| action.id == id)
    }

    pub fn empty_text(&self) -> Option<&str> {
        self.empty.as_ref().map(|empty| empty.title.as_str())
    }
}

#[derive(Deserialize)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    /// This system's keys for the command, in the engine's grammar.
    pub keys: Vec<String>,
}

#[derive(Deserialize)]
struct Empty {
    title: String,
}

#[derive(Deserialize)]
pub struct Format {
    pub id: String,
    pub name: String,
    pub group: String,
}

#[derive(Deserialize)]
pub struct Section {
    pub rows: Vec<Row>,
}

#[derive(Deserialize, PartialEq)]
pub struct Row {
    pub id: ItemRef,
    pub title: Option<String>,
    pub bylines: Vec<String>,
    pub year: Option<String>,
    pub date_text: Option<String>,
}

impl Row {
    pub fn date(&self) -> Option<&str> {
        [self.date_text.as_deref(), self.year.as_deref()]
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|date| !date.is_empty())
    }
}

#[derive(Clone, Deserialize)]
pub struct Preview {
    pub ticket: String,
    pub content_hash: String,
    pub text: String,
}

#[derive(Deserialize)]
pub struct Status {
    pub text: String,
}

#[derive(Deserialize)]
struct Grant {
    text: String,
}

impl Stream {
    pub fn turn(&mut self, turn: Turn) -> io::Result<Reply> {
        match turn {
            Turn::Open(file) => self.open(file).map(|opened| Reply::Opened(opened, None)),
            Turn::ReadSettings => self
                .request(PickerMethod::SettingsRead.as_str(), json!(SettingsReadRequest::Read {}))
                .map(Reply::Settings),
            Turn::SetPreference(key, value) => self
                .change_settings(SettingsChangeRequest::Set { key, value })
                .map(Reply::Settings),
            Turn::SetKey(command, binding) => self
                .change_settings(SettingsChangeRequest::SetKey { command, binding })
                .map(Reply::Settings),
            Turn::OpenSettingsFile => self
                .change_settings(SettingsChangeRequest::PrepareFile {})
                .map(Reply::SettingsFile),
            Turn::ResetSettings => self
                .change_settings(SettingsChangeRequest::ResetAll {})
                .map(Reply::Settings),
            Turn::ChooseLibrary(file) => {
                let saved = self.change_settings(SettingsChangeRequest::ChooseFile { file })?;
                self.open(None)
                    .map(|opened| Reply::Opened(opened, Some(Box::new(saved))))
            }
            Turn::Search(query) => self.act(json!({ "intent": "type", "query": query })),
            Turn::Move(step) => self.act(json!({ "intent": "move", "step": step })),
            Turn::Highlight(item) => self.act(json!({ "intent": "highlight", "item": item })),
            Turn::UseFormat(id) => self.act(json!({ "intent": "use-format", "id": id })),
            Turn::Copy(preview, delivery) => {
                let grant: Grant = self.request(
                    "picker/deliver",
                    json!({
                        "ticket": preview.ticket, "content_hash": preview.content_hash,
                        "paste": false, "delivery": delivery,
                    }),
                )?;
                Ok(Reply::Copy(grant.text))
            }
        }
    }

    fn open(&mut self, file: Option<String>) -> io::Result<Opened> {
        let mut opened: Opened = self.request(
            "picker/open",
            json!({ "file": file, "language": catalogue::language() }),
        )?;
        let copy = if opened.paste_enabled { "copy-only" } else { "paste-off" };
        opened.state = self.request(
            "picker/act",
            json!({
                "intent": "presentation",
                "presentation": {
                    "copy": copy, "notice_surface": PickerNoticeSurface::CopyOnlyStatus,
                },
            }),
        )?;
        Ok(opened)
    }

    fn change_settings(&mut self, request: SettingsChangeRequest) -> io::Result<SettingsState> {
        self.request(PickerMethod::SettingsChange.as_str(), json!(request))
    }

    fn act(&mut self, params: Value) -> io::Result<Reply> {
        self.request("picker/act", params).map(Reply::State)
    }

    fn request<T: serde::de::DeserializeOwned>(&mut self, method: &str, params: Value) -> io::Result<T> {
        self.id += 1;
        let request = json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params });
        protocol::write_frame(&mut self.input, &request).map_err(io::Error::other)?;
        let reply = protocol::read_response_frame(&mut self.output)
            .map_err(io::Error::other)?
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        decode(reply, self.id)
    }

    pub fn acknowledge(&mut self, copied: bool) -> io::Result<()> {
        protocol::write_frame(&mut self.input, &json!(copied)).map_err(io::Error::other)
    }
}

/// A refusal that names its reason, in the engine's words.
#[derive(Debug)]
struct Refused(String);

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// The engine's words for a refusal with a reason; a bare refusal has none.
pub fn refusal(error: &io::Error) -> Option<&str> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Refused>())
        .map(|refused| refused.0.as_str())
}

/// The result of the reply to request `id`; a refusal is `InvalidInput`.
fn decode<T: serde::de::DeserializeOwned>(mut reply: Value, id: u64) -> io::Result<T> {
    if reply["jsonrpc"] != "2.0" || reply["id"] != id {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if let Some(error) = reply.get_mut("error") {
        let data = &mut error["data"];
        if data.get("reason").is_none() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let words = serde_json::from_value::<Message>(data["message"].take())
            .map(|message| catalogue::message(&message, catalogue::Audience::App));
        return Err(match words {
            Ok(words) => io::Error::new(io::ErrorKind::InvalidInput, Refused(words)),
            Err(_) => io::ErrorKind::InvalidInput.into(),
        });
    }
    serde_json::from_value(reply["result"].take()).map_err(io::Error::other)
}

pub fn absolute_filename(path: &OsStr) -> io::Result<String> {
    std::path::absolute(path)?
        .into_os_string()
        .into_string()
        .map_err(|_| io::ErrorKind::InvalidInput.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_warning_stays_visible_with_a_copyable_match() {
        use ibis_core::contract::Language;
        use ibis_core::contract::picker::{PickerIntent, PickerNoticeCopyReason, PickerPresentation};
        use ibis_engine::picker::{PickerSession, open_result};
        use ibis_engine::{Cancellation, Engine};

        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/bibtex/picker-library-warning.bib");
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file_observed(&path, &Cancellation::default()).unwrap();
        let mut picker = PickerSession::default();
        let source = ibis_engine::settings::LibrarySetting::Bibtex(path.clone());
        open_result(
            &path.with_extension("json"),
            None,
            None,
            Some(&source),
            None,
            Language::English,
            |scope, opening| picker.open(&engine, opening, scope.clone(), Vec::new(), Language::English, None),
        );
        picker
            .act(
                &engine,
                PickerIntent::Presentation {
                    presentation: PickerPresentation {
                        copy: Some(PickerNoticeCopyReason::CopyOnly),
                        notice_surface: PickerNoticeSurface::CopyOnlyStatus,
                        ..PickerPresentation::default()
                    },
                },
            )
            .unwrap();
        picker
            .act(
                &engine,
                PickerIntent::UseFormat {
                    id: Some("pandoc".into()),
                },
            )
            .unwrap();
        let reply = picker
            .act(
                &engine,
                PickerIntent::Type {
                    query: "lantern".into(),
                },
            )
            .unwrap();
        let reply = serde_json::to_value(reply).unwrap();
        assert_eq!(reply["notice"]["kind"], "problem");
        let state: State = serde_json::from_value(reply).unwrap();

        assert_eq!(state.sections.iter().flat_map(|section| &section.rows).count(), 1);
        assert_eq!(state.notice.unwrap().text, "1 entry to check");
        assert!(state.screen.action("copy").unwrap().enabled);
        assert_eq!(state.preview.unwrap().text, "[@lantern]");
    }

    /// The shell turns `ibis`'s daemon tests capture into `target/shell-replies`
    /// (`cargo test -p ibis --locked --test daemon shell_replies`) decode into
    /// this picker's own types, and refusals reach it as refusals.
    #[test]
    fn captured_shell_replies_decode_into_the_picker_types() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shell-replies");
        let files = std::fs::read_dir(&folder)
            .unwrap_or_else(|error| panic!("no captured shell replies in {}: {error}", folder.display()));
        let mut turns = std::collections::BTreeMap::new();
        for file in files {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let transcript: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            // Requests and replies in wire order; the shell's acknowledgement of a grant is a bare boolean.
            let frames: Vec<&Value> = transcript["transcript"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|frame| !frame["shell"].is_boolean())
                .collect();
            for (index, pair) in frames.chunks(2).enumerate() {
                let request = &pair[0]["shell"];
                let reply = pair[1]["engine"].clone();
                let id = request["id"].as_u64().unwrap();
                turns.insert(
                    (name.clone(), index),
                    (request["method"].as_str().unwrap().to_owned(), id, reply),
                );
            }
        }
        assert!(!turns.is_empty(), "no captured shell replies in {}", folder.display());

        // Every reply to a method this picker sends decodes, or is refused as a refusal.
        for ((name, index), (method, id, reply)) in &turns {
            let decoded = match method.as_str() {
                "settings/read" | "settings/change" => decode::<SettingsState>(reply.clone(), *id).map(drop),
                "picker/open" => decode::<Opened>(reply.clone(), *id).map(drop),
                "picker/act" => decode::<State>(reply.clone(), *id).map(drop),
                "picker/deliver" => decode::<Grant>(reply.clone(), *id).map(drop),
                _ => continue,
            };
            match decoded {
                Err(error) if reply.get("error").is_some() => {
                    assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name} turn {index}");
                }
                decoded => decoded.unwrap_or_else(|error| panic!("{name} turn {index}: {error}")),
            }
        }

        let turn = |name: &str, index: usize| {
            let (_, id, reply) = &turns[&(name.to_owned(), index)];
            (reply.clone(), *id)
        };
        let (reply, id) = turn("settings-change.choose-file", 0);
        let settings: SettingsState = decode(reply, id).unwrap();
        assert_eq!(settings.libraries[0].name, "invented.bib");
        assert!(!settings.libraries[0].missing);
        let (reply, id) = turn("picker-open", 0);
        let opened: Opened = decode(reply, id).unwrap();
        assert_eq!(opened.libraries[0].condition, "ready");
        assert!(!opened.formats.is_empty());
        let (reply, id) = turn("picker-act", 0);
        let lantern: State = decode(reply, id).unwrap();
        let titles: Vec<_> = lantern
            .sections
            .iter()
            .flat_map(|section| &section.rows)
            .map(|row| row.title.as_deref())
            .collect();
        assert!(titles.contains(&Some("Invented Lantern")), "{titles:?}");
        assert_eq!(lantern.preview.unwrap().text, "[@lantern]");
        let (reply, id) = turn("picker-deliver", 0);
        let grant: Grant = decode(reply, id).unwrap();
        assert_eq!(grant.text, "[@lantern; @bridge]");
        let (reply, id) = turn("picker-deliver", 1);
        let after: State = decode(reply, id).unwrap();
        assert_eq!(after.preview.unwrap().text, "[@lantern]");
        for refused in [
            "settings-change.refused",
            "picker-deliver.refused",
            "picker-act.refused-in-practice",
        ] {
            let (reply, id) = turn(refused, 0);
            assert_eq!(
                decode::<Value>(reply, id).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{refused}"
            );
        }
        // A refusal with a reason carries the engine's words for the shell to show.
        let (reply, id) = turn("settings-change.not-a-library", 0);
        let error = decode::<Value>(reply, id).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        let words = refusal(&error).expect("a reason in words");
        assert!(words.contains("CSL-JSON"), "{words}");
        // A reply to another request is never taken for this one.
        let (reply, id) = turn("picker-open", 0);
        assert_eq!(
            decode::<Value>(reply, id + 1).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn row_date_prefers_date_text_and_leaves_undated_rows_quiet() {
        for (date_text, year, expected) in [
            (Some("2026-03-04"), Some("2026"), Some("2026-03-04")),
            (Some("read 2026-03-04"), None, Some("read 2026-03-04")),
            (None, Some("2026"), Some("2026")),
            (Some(" "), Some("2026"), Some("2026")),
            (None, None, None),
        ] {
            let row: Row = serde_json::from_value(json!({
                "id": { "library": "test-library", "key": "lanterns" },
                "title": "A guide to lanterns",
                "bylines": [],
                "date_text": date_text,
                "year": year
            }))
            .unwrap();
            assert_eq!(row.date(), expected);
        }
    }
}
