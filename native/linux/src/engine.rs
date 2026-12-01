//! The shell's subset of the existing framed picker stream.
use ibis_core::contract::ItemRef;
use ibis_engine::settings::native::{SettingsChangeRequest, SettingsPatch, SettingsReadRequest};
use ibis_engine::{PickerMethod, catalogue, protocol, settings::SearchGlyph};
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
    SetSearchGlyph(SearchGlyph),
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
    State(State),
    Copy(String),
}

#[derive(Deserialize)]
pub struct SettingsState {
    pub search_glyph: String,
    pub picker_search_glyph: SearchGlyph,
    pub library: Option<SavedLibrary>,
    pub library_extensions: Vec<String>,
}

#[derive(Deserialize)]
pub struct SavedLibrary {
    pub name: String,
    pub file: Option<String>,
    pub missing: bool,
}

#[derive(Deserialize)]
pub struct Opened {
    pub search_glyph: SearchGlyph,
    pub library_extensions: Vec<String>,
    pub formats: Vec<Format>,
    pub library: Option<OpenedLibrary>,
    pub status: Vec<Status>,
    pub state: State,
}

#[derive(Deserialize)]
pub struct OpenedLibrary {
    pub name: String,
    pub file: Option<String>,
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
    pub status: Vec<Status>,
}

impl State {
    pub fn notice_text(&self) -> Option<&str> {
        let notice = self.notice.as_ref();
        if notice.is_some_and(|notice| notice.kind == "copy")
            && let Some(warning) = self.status.iter().find(|status| status.kind == "library")
        {
            return Some(&warning.text);
        }
        notice
            .or_else(|| self.status.first())
            .map(|message| message.text.as_str())
    }
}

#[derive(Deserialize)]
pub struct Format {
    pub id: String,
    pub name: String,
    pub can_keep_order: bool,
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
    problem: Option<Status>,
}

impl Preview {
    pub fn checked(self) -> Option<Self> {
        (self.problem.is_none() && !self.ticket.is_empty()).then_some(self)
    }
}

#[derive(Clone, Deserialize)]
pub struct Status {
    kind: String,
    pub text: String,
}

impl Stream {
    pub fn turn(&mut self, turn: Turn) -> io::Result<Reply> {
        match turn {
            Turn::Open(file) => self.open(file).map(|opened| Reply::Opened(opened, None)),
            Turn::ReadSettings => self
                .request(PickerMethod::SettingsRead.as_str(), json!(SettingsReadRequest::Read {}))
                .map(Reply::Settings),
            Turn::SetSearchGlyph(glyph) => self
                .change_settings(SettingsChangeRequest::Apply {
                    patch: SettingsPatch {
                        search_glyph: Some(glyph),
                        ..SettingsPatch::default()
                    },
                })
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
                #[derive(Deserialize)]
                struct Grant {
                    text: String,
                }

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
        opened.state = self.request(
            "picker/act",
            json!({ "intent": "notice-context", "copy": "copy-only", "offers": [], "tip": false }),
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
        if reply["jsonrpc"] != "2.0" || reply["id"] != self.id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if reply.get("error").is_some() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        serde_json::from_value(reply["result"].clone()).map_err(io::Error::other)
    }

    pub fn acknowledge(&mut self, copied: bool) -> io::Result<()> {
        protocol::write_frame(&mut self.input, &json!(copied)).map_err(io::Error::other)
    }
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
    fn refused_preview_cannot_copy_and_ranked_notice_wins() {
        let state: State = serde_json::from_value(json!({
            "query": "Lanterns",
            "sections": [],
            "preview": {
                "ticket": "test-ticket", "content_hash": "test-hash", "text": "(Vale, 2026)",
                "problem": { "kind": "citation", "text": "Choose another format." }
            },
            "notice": { "kind": "problem", "text": "Choose another format." },
            "status": [{ "kind": "library", "text": "The library has changed." }]
        }))
        .unwrap();

        assert_eq!(state.notice_text(), Some("Choose another format."));
        assert!(state.preview.and_then(Preview::checked).is_none());
    }

    #[test]
    fn library_warning_stays_visible_with_a_copyable_match() {
        use ibis_engine::catalogue::Language;
        use ibis_engine::format::FormatFrom;
        use ibis_engine::picker::{PickerFormatScope, PickerIntent, PickerNoticeCopyReason, PickerSession};
        use ibis_engine::{Cancellation, Engine};

        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/bibtex/picker-library-warning.bib");
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file_observed(&path, &Cancellation::default()).unwrap();
        let mut picker = PickerSession::default();
        let scope = PickerFormatScope {
            format: Some("pandoc".into()),
            from: FormatFrom::Yours,
            usual_format: Some("pandoc".into()),
            remembers_for: None,
            remembered_for: None,
            project: None,
            requires_bibliography: false,
        };
        picker.open(&engine, true, scope, Vec::new(), Language::English, None);
        picker
            .act(
                &engine,
                PickerIntent::NoticeContext {
                    copy: Some(PickerNoticeCopyReason::CopyOnly),
                    offers: Vec::new(),
                    tip: false,
                    completed_deliveries: 0,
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
        assert_eq!(reply["notice"]["kind"], "copy");
        let state: State = serde_json::from_value(reply).unwrap();

        assert_eq!(state.sections.iter().flat_map(|section| &section.rows).count(), 1);
        assert_eq!(state.notice_text(), Some("1 entry to check"));
        assert_eq!(state.preview.and_then(Preview::checked).unwrap().text, "[@lantern]");
    }

    #[test]
    fn preview_requires_a_ticket() {
        for (ticket, can_copy) in [("", false), ("test-ticket", true)] {
            let preview: Preview = serde_json::from_value(json!({
                "ticket": ticket, "content_hash": "test-hash", "text": "(Vale, 2026)", "problem": null
            }))
            .unwrap();
            assert_eq!(preview.checked().is_some(), can_copy);
        }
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
