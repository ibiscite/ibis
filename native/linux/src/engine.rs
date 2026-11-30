//! The shell's subset of the existing framed picker stream.
use ibis_core::contract::ItemRef;
use ibis_engine::{catalogue, protocol};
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
    pub status: Vec<Status>,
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

impl Stream {
    pub fn turn(&mut self, turn: Turn) -> io::Result<Reply> {
        match turn {
            Turn::Open(file) => self.open(file).map(|opened| Reply::Opened(opened, None)),
            Turn::ReadSettings => self.request("settings", json!({})).map(Reply::Settings),
            Turn::ChooseLibrary(file) => {
                let saved = self.request("settings", json!({ "library_file": file }))?;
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
        self.request(
            "picker/open",
            json!({ "file": file, "language": catalogue::language() }),
        )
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
