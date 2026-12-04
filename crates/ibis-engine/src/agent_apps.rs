//! Shared read-only MCP setup for Settings and `ibis agents`.
//! Client commands own their formats; JSON edits preserve other settings,
//! keep private backups and refuse changed files, links and non-JSON.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub use ibis_core::contract::settings::{AgentAppId, AgentAppState};
use ibis_core::contract::settings::{SettingsAiApp, SettingsAiChangeRequest, SettingsAiOperation, SettingsAiResult};

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};

/// The server every app is given, as the plugin ships it.
pub const COMMAND: &str = "ibis";
pub const ARGS: [&str; 2] = ["mcp", "--app-libraries"];
pub const GUIDE: &str = "https://ibiscite.org/setup";
const CHANGED: &str = "ai-apps-changed";

/// How an app keeps its MCP servers.
#[derive(Clone, Copy)]
enum Store {
    /// A JSON file with servers under `key`; `typed` entries carry `"type": "stdio"`.
    /// Apps opened from the Dock or Start menu may not see the terminal's PATH,
    /// so `absolute` ones are given the full path of `ibis`.
    Json {
        file: fn(&Home) -> Option<PathBuf>,
        key: &'static str,
        typed: bool,
        absolute: bool,
    },
    /// The app's own command adds and removes servers; its file is only read.
    Program {
        program: &'static str,
        add: &'static [&'static str],
        remove: &'static [&'static str],
        file: fn(&Home) -> PathBuf,
        read: fn(&str) -> Result<Value, String>,
    },
    /// Set up in the app's own window: `steps` names the catalogue message.
    ByHand { steps: &'static str },
}

struct Client {
    id: AgentAppId,
    name: &'static str,
    store: Store,
    /// Whether the app is on this computer.
    found: fn(&Home) -> bool,
}

const CLIENTS: [Client; 9] = [
    Client {
        id: AgentAppId::ClaudeCode,
        name: "ai-app-name-claude-code",
        store: Store::Program {
            program: "claude",
            add: &[
                "mcp",
                "add",
                "--scope",
                "user",
                "--transport",
                "stdio",
                "ibis",
                "--",
                "ibis",
                "mcp",
                "--app-libraries",
            ],
            remove: &["mcp", "remove", "--scope", "user", "ibis"],
            file: |home| home.root.join(".claude.json"),
            read: |text| json_servers(text, "mcpServers"),
        },
        found: |home| home.find_program("claude").is_some() || home.root.join(".claude.json").is_file(),
    },
    Client {
        id: AgentAppId::ClaudeDesktop,
        name: "ai-app-name-claude-desktop",
        store: Store::Json {
            file: |home| {
                home.app_config("Claude")
                    .map(|dir| dir.join("claude_desktop_config.json"))
            },
            key: "mcpServers",
            typed: false,
            absolute: true,
        },
        found: |home| home.app_config("Claude").is_some_and(|dir| dir.is_dir()),
    },
    Client {
        id: AgentAppId::Codex,
        name: "ai-app-name-codex",
        store: Store::Program {
            program: "codex",
            add: &["mcp", "add", "ibis", "--", "ibis", "mcp", "--app-libraries"],
            remove: &["mcp", "remove", "ibis"],
            file: |home| home.codex().join("config.toml"),
            read: toml_servers,
        },
        found: |home| home.find_program("codex").is_some() || home.codex().is_dir(),
    },
    Client {
        id: AgentAppId::Cursor,
        name: "ai-app-name-cursor",
        store: Store::Json {
            file: |home| Some(home.root.join(".cursor").join("mcp.json")),
            key: "mcpServers",
            typed: false,
            absolute: false,
        },
        found: |home| home.root.join(".cursor").is_dir(),
    },
    Client {
        id: AgentAppId::Vscode,
        name: "ai-app-name-vscode",
        store: Store::Json {
            file: |home| home.app_config("Code").map(|dir| dir.join("User").join("mcp.json")),
            key: "servers",
            typed: true,
            absolute: false,
        },
        found: |home| home.app_config("Code").is_some_and(|dir| dir.join("User").is_dir()),
    },
    Client {
        id: AgentAppId::Gemini,
        name: "ai-app-name-gemini",
        store: Store::Json {
            file: |home| Some(home.root.join(".gemini").join("settings.json")),
            key: "mcpServers",
            typed: false,
            absolute: false,
        },
        found: |home| home.root.join(".gemini").is_dir(),
    },
    Client {
        id: AgentAppId::Windsurf,
        name: "ai-app-name-windsurf",
        store: Store::Json {
            file: |home| Some(home.root.join(".codeium").join("windsurf").join("mcp_config.json")),
            key: "mcpServers",
            typed: false,
            absolute: false,
        },
        found: |home| home.root.join(".codeium").join("windsurf").is_dir(),
    },
    Client {
        id: AgentAppId::LmStudio,
        name: "ai-app-name-lm-studio",
        store: Store::Json {
            file: |home| Some(home.root.join(".lmstudio").join("mcp.json")),
            key: "mcpServers",
            typed: false,
            absolute: true,
        },
        found: |home| home.root.join(".lmstudio").is_dir(),
    },
    Client {
        id: AgentAppId::Chatgpt,
        name: "ai-app-name-chatgpt",
        store: Store::ByHand {
            steps: "app-agent-steps-chatgpt",
        },
        found: |home| home.app_config("ChatGPT").is_some_and(|dir| dir.is_dir()),
    },
];

/// Where apps keep their settings, from the environment, so tests never touch real ones.
pub struct Home {
    pub root: PathBuf,
    /// macOS Application Support, Windows Roaming AppData or Linux XDG config.
    pub config: Option<PathBuf>,
    pub path: Vec<PathBuf>,
    /// Places to look for client CLIs beyond the launching process’s PATH.
    pub(crate) program_folders: Vec<PathBuf>,
    pub codex_home: Option<PathBuf>,
    /// The `ibis` connections name; None blocks the apps that need a full path.
    pub ibis: Option<IbisCommand>,
}

/// The `ibis` an app's connection starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IbisCommand {
    /// The running executable, used when the client needs a full path.
    Installed(PathBuf),
    /// The Microsoft Store package's own alias, given to every app: PATH may
    /// not hold it, or may hold another package's `ibis`.
    Packaged(PathBuf),
}

impl Home {
    /// Find the client settings and commands for this process. The running
    /// executable supplies the installed path even when PATH has another Ibis.
    pub fn here() -> Option<Self> {
        let root = std::env::home_dir()?;
        let config = if cfg!(target_os = "macos") {
            Some(root.join("Library/Application Support"))
        } else if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| Some(root.join(".config")))
        };
        let path = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default();
        let program_folders = if cfg!(target_os = "macos") {
            vec![
                root.join(".local/bin"),
                root.join(".claude/local"),
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/local/bin"),
            ]
        } else {
            Vec::new()
        };
        Some(Self {
            config,
            path,
            program_folders,
            codex_home: std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute()),
            ibis: std::env::current_exe().ok().map(installed_command),
            root,
        })
    }

    fn app_config(&self, app: &str) -> Option<PathBuf> {
        self.config.as_ref().map(|dir| dir.join(app))
    }

    fn codex(&self) -> PathBuf {
        self.codex_home.clone().unwrap_or_else(|| self.root.join(".codex"))
    }

    fn find(&self, program: &str, extra: &[PathBuf]) -> Option<PathBuf> {
        let names: Vec<String> = if cfg!(windows) {
            ["exe", "cmd", "bat"]
                .iter()
                .map(|ext| format!("{program}.{ext}"))
                .collect()
        } else {
            vec![program.to_owned()]
        };
        // A relative PATH entry would resolve against wherever this runs.
        self.path
            .iter()
            .chain(extra)
            .filter(|dir| dir.is_absolute())
            .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .find(|candidate| executable(candidate))
    }

    pub fn on_path(&self, program: &str) -> bool {
        self.find(program, &[]).is_some()
    }

    fn find_program(&self, program: &str) -> Option<PathBuf> {
        self.find(program, &self.program_folders)
    }
}

fn installed_command(path: PathBuf) -> IbisCommand {
    #[cfg(windows)]
    if path
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("WindowsApps"))
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        let alias = PathBuf::from(local).join("Microsoft/WindowsApps/ibis.exe");
        return IbisCommand::Packaged(alias);
    }
    IbisCommand::Installed(path)
}

pub fn executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// What an app has for `ibis` now.
#[derive(Debug, Clone, PartialEq, Serialize)]
enum Found {
    /// No entry, and nothing in the way of adding one.
    Missing,
    /// The entry Ibis would write, or one that runs the same command from another place.
    Connected(Value),
    /// Setup's entry, but its command needs an absolute executable path.
    Stale(Value),
    /// The Ibis plugin already gives this app the server.
    Plugin,
    /// Another `ibis` entry: shown, and replaced only on a yes.
    Different(Value),
    /// The file can't be changed safely; the reason says why.
    Blocked(String),
}

impl Found {
    fn entry(&self) -> Option<&Value> {
        match self {
            Self::Connected(entry) | Self::Stale(entry) | Self::Different(entry) => Some(entry),
            _ => None,
        }
    }
}

/// The entry setup writes, from any `ibis`: nothing added that removal would lose.
fn ours(entry: &Value) -> bool {
    entry["command"]
        .as_str()
        .map(Path::new)
        .and_then(Path::file_stem)
        .is_some_and(|stem| stem.eq_ignore_ascii_case(COMMAND))
        && entry["args"] == json!(ARGS)
        && entry.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| match name.as_str() {
                "command" | "args" => true,
                "type" => value == "stdio",
                // Claude Code writes an empty `env` of its own.
                "env" => value.as_object().is_some_and(serde_json::Map::is_empty),
                _ => false,
            })
        })
}

/// The entry as written, in the order people read it: `serde_json` would sort its keys.
fn entry(typed: bool, command: &str) -> String {
    let args = ARGS.map(|arg| format!("\"{arg}\"")).join(",");
    let kind = if typed { "\"type\":\"stdio\"," } else { "" };
    let command = Value::String(command.to_owned());
    format!("{{{kind}\"command\":{command},\"args\":[{args}]}}")
}

/// The servers in an app's own settings file; `Null` when it has none yet.
fn json_servers(text: &str, key: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| words("ai-apps-unreadable-json", &[]))?;
    Ok(value.get(key).cloned().unwrap_or(Value::Null))
}

fn toml_servers(text: &str) -> Result<Value, String> {
    let table: toml::Table = toml::from_str(text).map_err(|_| words("ai-apps-unreadable-toml", &[]))?;
    table.get("mcp_servers").map_or(Ok(Value::Null), |servers| {
        serde_json::to_value(servers).map_err(|_| words("ai-apps-unreadable-toml", &[]))
    })
}

fn read_file(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(words("ai-apps-unreadable-file", &[])),
        Ok(meta) if meta.file_type().is_symlink() => Err(words("ai-apps-file-link", &[])),
        Ok(meta) if !meta.is_file() => Err(words("ai-apps-file-type", &[])),
        Ok(_) => fs::read_to_string(path)
            .map(Some)
            .map_err(|_| words("ai-apps-unreadable-text", &[])),
    }
}

fn plugin_installed(home: &Home) -> bool {
    let path = home.root.join(".claude").join("plugins").join("installed_plugins.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|value| {
            value["plugins"]
                .as_object()
                .is_some_and(|plugins| plugins.keys().any(|name| name.starts_with("ibis@")))
        })
}

fn state(client: &Client, home: &Home) -> Found {
    let servers = match client.store {
        Store::ByHand { .. } => return Found::Missing,
        Store::Json { file, key, .. } => {
            let Some(path) = file(home) else {
                return Found::Blocked(words("ai-apps-unknown-folder", &[]));
            };
            match read_file(&path) {
                Err(reason) => return Found::Blocked(reason),
                Ok(None) => return Found::Missing,
                Ok(Some(text)) if text.trim().is_empty() => return Found::Missing,
                Ok(Some(text)) => match serde_json::from_str::<Value>(&text) {
                    Ok(Value::Object(object)) => match object.get(key) {
                        None => return Found::Missing,
                        Some(Value::Object(servers)) => Value::Object(servers.clone()),
                        Some(_) => return Found::Blocked(words("ai-apps-server-object", &[("key", key)])),
                    },
                    _ => return Found::Blocked(words("ai-apps-plain-json", &[])),
                },
            }
        }
        Store::Program { file, read, .. } => {
            // Only read, so a linked dotfile is fine; the app's own command writes it.
            let servers = match fs::read_to_string(file(home)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Null,
                Err(_) => return Found::Blocked(words("ai-apps-unreadable-file", &[])),
                Ok(text) => match read(&text) {
                    Ok(servers) => servers,
                    Err(reason) => return Found::Blocked(reason),
                },
            };
            if servers.get(COMMAND).is_none() && client.id == AgentAppId::ClaudeCode && plugin_installed(home) {
                return Found::Plugin;
            }
            servers
        }
    };
    match servers.get(COMMAND) {
        None => Found::Missing,
        Some(entry) if ours(entry) => {
            let command = entry["command"].as_str().map(Path::new);
            let needs_path = match &home.ibis {
                Some(IbisCommand::Packaged(alias)) => command != Some(alias.as_path()),
                _ => command.is_none_or(|path| {
                    if path.is_absolute() {
                        !durable(path) || !executable(path)
                    } else {
                        client.needs_full_path() || path != Path::new(COMMAND) || !home.on_path(COMMAND)
                    }
                }),
            };
            if needs_path {
                Found::Stale(entry.clone())
            } else {
                Found::Connected(entry.clone())
            }
        }
        Some(entry) => Found::Different(entry.clone()),
    }
}

/// One app's immutable plan. Only this module can construct a plan or choose its file.
#[derive(Clone, Serialize, schemars::JsonSchema)]
pub struct AgentApp {
    pub id: AgentAppId,
    pub name: String,
    pub found: bool,
    pub state: AgentAppState,
    /// Pins the entry and proposed command shown in this observation.
    pub revision: ibis_core::contract::Fingerprint,
    /// The terminal's status detail, or the reason/steps for blocked/by-hand apps.
    pub detail: String,
    /// The exact before/after entry, also used by the terminal's replacement question.
    pub diff: Option<String>,
    #[serde(skip)]
    client: &'static Client,
    #[serde(skip)]
    planned: Found,
}

/// Stable terminal/report outcomes, also used to distinguish refused native changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Connected,
    NotConnected,
    Stale,
    Different,
    Blocked,
    ByHand,
    WouldReplace,
    WouldConnect,
    Unchanged,
    Kept,
    Failed,
    Replaced,
    WouldRemove,
    Removed,
}
impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::NotConnected => "not-connected",
            Self::Stale => "stale",
            Self::Different => "different",
            Self::Blocked => "blocked",
            Self::ByHand => "by-hand",
            Self::WouldReplace => "would-replace",
            Self::WouldConnect => "would-connect",
            Self::Unchanged => "unchanged",
            Self::Kept => "kept",
            Self::Failed => "failed",
            Self::Replaced => "replaced",
            Self::WouldRemove => "would-remove",
            Self::Removed => "removed",
        }
    }
}

/// The result of a planned change, including unchanged and dry-run outcomes.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct Change {
    pub outcome: Outcome,
    pub detail: String,
}

impl Change {
    fn new(outcome: Outcome, detail: String) -> Self {
        Self { outcome, detail }
    }
}

impl Client {
    fn needs_full_path(&self) -> bool {
        matches!(self.store, Store::Json { absolute: true, .. })
    }
}

fn durable(path: &Path) -> bool {
    path.is_absolute()
        && !path.starts_with("/Volumes")
        && !path.components().any(|part| part.as_os_str() == "AppTranslocation")
}

fn blocked_command(home: &Home, absolute: bool) -> Option<&'static str> {
    match &home.ibis {
        Some(IbisCommand::Installed(path)) if !durable(path) => Some("ai-apps-move-to-applications"),
        None if absolute || !home.on_path(COMMAND) => Some("ai-apps-command-needed"),
        _ => None,
    }
}

fn command(home: &Home, absolute: bool) -> String {
    match &home.ibis {
        Some(IbisCommand::Packaged(path)) => path.to_string_lossy().into_owned(),
        Some(IbisCommand::Installed(path)) if absolute || !home.on_path(COMMAND) => path.to_string_lossy().into_owned(),
        _ => COMMAND.to_owned(),
    }
}

fn wanted(client: &Client, home: &Home) -> String {
    let typed = matches!(client.store, Store::Json { typed: true, .. });
    entry(typed, &command(home, client.needs_full_path()))
}

/// An app's own add command, naming the command its connection starts.
fn add_args<'a>(add: &'a [&'a str], command: &'a str) -> Vec<&'a str> {
    let starts = add.iter().position(|arg| *arg == "--").map(|separator| separator + 1);
    add.iter()
        .enumerate()
        .map(|(index, arg)| if Some(index) == starts { command } else { arg })
        .collect()
}

fn words(id: &str, args: &[(&str, &str)]) -> String {
    crate::catalogue::text(id, None, args).unwrap_or_else(|| id.to_owned())
}

fn manual_steps(home: &Home, steps: &str) -> String {
    words(steps, &[("command", &command(home, false)), ("args", &ARGS.join(" "))])
}

/// POSIX shell quoting; a command can be copied even when its path contains spaces or quotes.
fn shell_command(program: &str, args: &[&str]) -> String {
    std::iter::once(program)
        .chain(args.iter().copied())
        .map(|arg| {
            if !arg.is_empty()
                && arg
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
            {
                arg.to_owned()
            } else {
                format!("'{}'", arg.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn manual_command(client: &Client, home: &Home, planned: &Found) -> Option<String> {
    let Store::Program {
        program, add, remove, ..
    } = client.store
    else {
        return None;
    };
    if home.find_program(program).is_some() {
        return None;
    }
    let path = command(home, true);
    Some(match planned {
        Found::Connected(_) => shell_command(program, remove),
        Found::Stale(_) | Found::Different(_) => format!(
            "{} && {}",
            shell_command(program, remove),
            shell_command(program, &add_args(add, &path))
        ),
        _ => shell_command(program, &add_args(add, &path)),
    })
}

fn observe(client: &'static Client, home: &Home) -> AgentApp {
    let planned = state(client, home);
    let manual = manual_command(client, home, &planned);
    let blocked = blocked_command(home, client.needs_full_path());
    let (state, detail) = match (&planned, client.store) {
        (Found::Plugin, _) => (AgentAppState::Plugin, words("ai-apps-plugin", &[])),
        (Found::Blocked(reason), _) => (AgentAppState::Blocked, reason.clone()),
        (Found::Missing | Found::Stale(_) | Found::Different(_), _) if blocked.is_some() => {
            (AgentAppState::Blocked, words(blocked.unwrap_or_default(), &[]))
        }
        (_, Store::ByHand { steps }) => (AgentAppState::ByHand, manual_steps(home, steps)),
        (_, _) if manual.is_some() => (AgentAppState::Command, manual.unwrap_or_default()),
        (Found::Connected(_), _) => (AgentAppState::Connected, String::new()),
        (Found::Missing, _) => (AgentAppState::NotConnected, "run: ibis agents setup".into()),
        (Found::Stale(_), _) => (
            AgentAppState::Stale,
            "its ibis command needs a usable full path; run: ibis agents setup".into(),
        ),
        (Found::Different(entry), _) => (AgentAppState::Different, format!("its ibis entry is {entry}")),
    };
    let wanted = if state == AgentAppState::Command {
        entry(false, &command(home, true))
    } else {
        wanted(client, home)
    };
    let diff = match &planned {
        Found::Different(old) | Found::Stale(old) => Some(format!("- \"ibis\": {old}\n+ \"ibis\": {wanted}")),
        _ => None,
    };
    let found = (client.found)(home);
    let revision = ibis_core::contract::Fingerprint::of_bytes(
        json!([client.id, planned, wanted, found, state]).to_string().as_bytes(),
    );
    AgentApp {
        revision,
        id: client.id,
        name: words(client.name, &[]),
        found,
        state,
        detail,
        diff,
        client,
        planned,
    }
}

/// The named apps, in catalogue order, for Settings declaration.
pub(crate) fn labels() -> impl Iterator<Item = (AgentAppId, &'static str)> {
    CLIENTS.iter().map(|client| (client.id, client.name))
}

pub fn settings(home: &Home) -> SettingsAiResult {
    let apps = list(home)
        .into_iter()
        .filter(AgentApp::visible)
        .map(|app| SettingsAiApp {
            app: app.id,
            state: app.state,
            revision: app.revision,
            value: match app.state {
                AgentAppState::Blocked | AgentAppState::ByHand => Some(app.detail),
                AgentAppState::Command => Some(match app.diff {
                    Some(diff) => words("ai-apps-manual-preview", &[("command", &app.detail), ("diff", &diff)]),
                    None => app.detail,
                }),
                AgentAppState::Stale | AgentAppState::Different => app.diff,
                _ => None,
            },
        })
        .collect();
    let setup = if blocked_command(home, false).is_none() {
        format!(r#"{{"mcpServers":{{"ibis":{}}}}}"#, entry(false, &command(home, false)))
    } else {
        String::new()
    };
    SettingsAiResult {
        apps,
        setup,
        outcome: None,
    }
}

pub fn change_settings(home: &Home, request: SettingsAiChangeRequest) -> SettingsAiResult {
    // Plan and write in one turn, even when more than one Settings window connects.
    static CHANGE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _change = CHANGE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let outcome = CLIENTS.iter().find(|client| client.id == request.app).map_or_else(
        || words(CHANGED, &[]),
        |client| {
            let app = observe(client, home);
            if !app.visible() || app.revision != request.revision {
                return words(CHANGED, &[]);
            }
            if app.state == AgentAppState::Plugin {
                return words("ai-apps-plugin", &[]);
            }
            let change = match request.operation {
                SettingsAiOperation::Connect => app.connect(home, true, false, true),
                SettingsAiOperation::Remove => app.disconnect(home, true, false),
            };
            match change.outcome {
                Outcome::Connected | Outcome::Replaced => words("ai-apps-connected-outcome", &[("app", &app.name)]),
                Outcome::Removed => words("ai-apps-removed-outcome", &[("app", &app.name)]),
                Outcome::NotConnected => words("ai-apps-not-connected", &[]),
                _ => change.detail,
            }
        },
    );
    SettingsAiResult {
        outcome: Some(outcome),
        ..settings(home)
    }
}

/// Every supported app, with found apps first and catalogue order within each group.
pub fn list(home: &Home) -> Vec<AgentApp> {
    let mut apps: Vec<_> = CLIENTS.iter().map(|client| observe(client, home)).collect();
    apps.sort_by_key(|app| !app.found);
    apps
}

/// The CLI's plan, in catalogue order: named apps, or only the apps found here.
pub fn plan(home: &Home, chosen: &[&str]) -> Vec<AgentApp> {
    CLIENTS
        .iter()
        .filter(|client| {
            if chosen.is_empty() {
                (client.found)(home)
            } else {
                chosen.contains(&client.id.as_str())
            }
        })
        .map(|client| observe(client, home))
        .collect()
}

/// Supported IDs for command-line validation, from the same client table.
pub fn ids() -> impl Iterator<Item = &'static str> {
    CLIENTS.iter().map(|client| client.id.as_str())
}

impl AgentApp {
    fn visible(&self) -> bool {
        self.found || self.planned.entry().is_some() || self.planned == Found::Plugin
    }

    pub fn would_change(&self, setup: bool) -> bool {
        if matches!(self.state, AgentAppState::ByHand | AgentAppState::Command)
            || (setup && self.state == AgentAppState::Blocked)
        {
            return false;
        }
        match self.planned {
            Found::Missing | Found::Different(_) => setup && !matches!(self.client.store, Store::ByHand { .. }),
            Found::Connected(_) => !setup,
            Found::Stale(_) => true,
            _ => false,
        }
    }

    pub fn status(&self) -> Change {
        let outcome = match self.state {
            AgentAppState::Connected | AgentAppState::Plugin => Outcome::Connected,
            AgentAppState::NotConnected => Outcome::NotConnected,
            AgentAppState::Stale => Outcome::Stale,
            AgentAppState::Different => Outcome::Different,
            AgentAppState::Blocked => Outcome::Blocked,
            AgentAppState::ByHand | AgentAppState::Command => Outcome::ByHand,
        };
        Change {
            outcome,
            detail: self.detail.clone(),
        }
    }

    /// Replacement is explicit; operations never prompt.
    pub fn connect(&self, home: &Home, write: bool, dry_run: bool, replace: bool) -> Change {
        let client = self.client;
        let planned = &self.planned;
        if self.state == AgentAppState::Command {
            return Change::new(Outcome::ByHand, self.detail.clone());
        }
        let replacing = match planned {
            Found::Connected(_) => return Change::new(Outcome::Connected, "already connected".into()),
            Found::Plugin => {
                return Change::new(
                    Outcome::Connected,
                    "the Ibis plugin already connects it; nothing added, so it isn't there twice".into(),
                );
            }
            Found::Blocked(reason) => {
                return Change::new(Outcome::Blocked, reason.clone());
            }
            Found::Missing => None,
            Found::Different(old) | Found::Stale(old) => Some(old),
        };
        if let Some(reason) = blocked_command(home, client.needs_full_path()) {
            return Change::new(Outcome::Blocked, words(reason, &[]));
        }
        if let Store::ByHand { steps } = client.store {
            return Change::new(Outcome::ByHand, manual_steps(home, steps));
        }
        let wanted = wanted(client, home);
        let diff = replacing
            .as_ref()
            .map(|old| format!("- \"ibis\": {old}\n+ \"ibis\": {wanted}"));
        if dry_run {
            return match diff {
                Some(diff) => Change::new(Outcome::WouldReplace, diff),
                None => Change::new(Outcome::WouldConnect, String::new()),
            };
        }
        if !write {
            return Change::new(Outcome::Unchanged, String::new());
        }
        if let Some(diff) = &diff
            && matches!(planned, Found::Different(_))
            && !replace
        {
            return Change::new(
                Outcome::Kept,
                format!("its own ibis entry was kept; replace it with --replace\n{diff}"),
            );
        }
        if state(client, home) != *planned {
            return Change::new(Outcome::Failed, words(CHANGED, &[]));
        }
        let done = match client.store {
            Store::Json { file, key, .. } => file(home)
                .ok_or_else(|| words("ai-apps-unknown-folder", &[]))
                .and_then(|path| edit_json(&path, key, planned.entry(), Some(wanted))),
            Store::Program {
                program, add, remove, ..
            } => {
                let deadline = program_deadline();
                let removed = if replacing.is_some() {
                    run_program(home, program, remove, deadline)
                } else {
                    Ok(())
                };
                removed.and_then(|()| {
                    let command = command(home, client.needs_full_path());
                    run_program(home, program, &add_args(add, &command), deadline).map_err(|reason| match &replacing {
                        Some(old) => words(
                            "ai-apps-partial-replace",
                            &[("reason", &reason), ("entry", &old.to_string())],
                        ),
                        None => reason,
                    })
                })
            }
            Store::ByHand { .. } => Ok(()),
        };
        match (done, replacing) {
            (Ok(()), Some(_)) => Change::new(Outcome::Replaced, diff.unwrap_or_default()),
            (Ok(()), None) => Change::new(Outcome::Connected, "added; start a new session in the app".into()),
            (Err(reason), _) => Change::new(Outcome::Failed, reason),
        }
    }

    /// Remove only the entry setup owns, after rechecking the plan.
    pub fn disconnect(&self, home: &Home, write: bool, dry_run: bool) -> Change {
        let client = self.client;
        let planned = &self.planned;
        if self.state == AgentAppState::Command {
            return Change::new(Outcome::ByHand, self.detail.clone());
        }
        match planned {
            Found::Missing => return Change::new(Outcome::NotConnected, String::new()),
            Found::Plugin => {
                return Change::new(
                    Outcome::Kept,
                    "connected through the Ibis plugin; remove it with: claude plugin uninstall ibis@ibiscite".into(),
                );
            }
            Found::Different(old) => {
                return Change::new(
                    Outcome::Kept,
                    words("ai-apps-kept-entry", &[("entry", &old.to_string())]),
                );
            }
            Found::Blocked(reason) => return Change::new(Outcome::Blocked, reason.clone()),
            Found::Connected(_) | Found::Stale(_) => {}
        }
        if let Store::ByHand { steps } = client.store {
            return Change::new(Outcome::ByHand, manual_steps(home, steps));
        }
        if dry_run {
            return Change::new(Outcome::WouldRemove, String::new());
        }
        if !write {
            return Change::new(Outcome::Unchanged, String::new());
        }
        if state(client, home) != *planned {
            return Change::new(Outcome::Failed, words(CHANGED, &[]));
        }
        let done = match client.store {
            Store::Json { file, key, .. } => file(home)
                .ok_or_else(|| words("ai-apps-unknown-folder", &[]))
                .and_then(|path| edit_json(&path, key, planned.entry(), None)),
            Store::Program { program, remove, .. } => run_program(home, program, remove, program_deadline()),
            Store::ByHand { .. } => Ok(()),
        };
        match done {
            Ok(()) => Change::new(Outcome::Removed, String::new()),
            Err(reason) => Change::new(Outcome::Failed, reason),
        }
    }
}

fn program_deadline() -> std::time::Instant {
    std::time::Instant::now() + std::time::Duration::from_secs(10)
}

fn run_program(home: &Home, program: &str, args: &[&str], deadline: std::time::Instant) -> Result<(), String> {
    let path = home
        .find_program(program)
        .ok_or_else(|| words("ai-apps-program-missing", &[("program", program)]))?;
    let mut command = std::process::Command::new(path);
    // The engine daemon has no console: without this, each client command
    // would open a console window.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    if let Some(config) = &home.config {
        command.env("APPDATA", config).env("XDG_CONFIG_HOME", config);
    }
    let child = command
        .args(args)
        .env("HOME", &home.root)
        .env("USERPROFILE", &home.root)
        .env("CODEX_HOME", home.codex())
        .env(
            "PATH",
            std::env::join_paths(home.path.iter().chain(&home.program_folders))
                .map_err(|_| words("ai-apps-program-path", &[]))?,
        )
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| words("ai-apps-program-start", &[("program", program)]))?;
    finish_program(child, program, args, deadline)
}

/// Kill and reap a client that hangs, so later changes can proceed.
fn finish_program(
    mut child: std::process::Child,
    program: &str,
    args: &[&str],
    deadline: std::time::Instant,
) -> Result<(), String> {
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(words("ai-apps-program-wait", &[("program", program)]));
            }
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(words("ai-apps-program-timeout", &[("program", program)]));
        }
        std::thread::sleep(remaining.min(std::time::Duration::from_millis(10)));
    };
    if status.success() {
        Ok(())
    } else {
        Err(words(
            "ai-apps-program-failed",
            &[("command", &shell_command(program, args))],
        ))
    }
}

/// Put `entry` under `key` as `ibis`, or take `ibis` out when it is `None`,
/// keeping every other value's text and order, and the file's indentation.
fn edit_json(path: &Path, key: &str, expected: Option<&Value>, entry: Option<String>) -> Result<(), String> {
    let before = read_file(path)?;
    let text = before.as_deref().unwrap_or_default();
    let mut top: IndexMap<String, Box<RawValue>> = if text.trim().is_empty() {
        IndexMap::new()
    } else {
        serde_json::from_str(text).map_err(|_| words("ai-apps-plain-json", &[]))?
    };
    let mut servers: IndexMap<String, Box<RawValue>> = match top.get(key) {
        Some(raw) => serde_json::from_str(raw.get()).map_err(|_| words("ai-apps-server-object", &[("key", key)]))?,
        None => IndexMap::new(),
    };
    // Compare the entry in the very bytes being edited, even if another app
    // saved after the observation. Changes to other keys are preserved.
    let current = servers
        .get(COMMAND)
        .map(|entry| serde_json::from_str::<Value>(entry.get()))
        .transpose()
        .map_err(|_| words("ai-apps-unreadable-json", &[]))?;
    if current.as_ref() != expected {
        return Err(words(CHANGED, &[]));
    }
    match entry {
        Some(entry) => {
            let raw = RawValue::from_string(entry).map_err(|_| words("ai-apps-entry-write", &[]))?;
            servers.insert(COMMAND.to_owned(), raw);
        }
        None => {
            servers.shift_remove(COMMAND);
        }
    }
    let raw = serde_json::value::to_raw_value(&servers).map_err(|_| words("ai-apps-entry-write", &[]))?;
    top.insert(key.to_owned(), raw);
    let compact = serde_json::to_string(&top).map_err(|_| words("ai-apps-file-write", &[]))?;
    let mut written = indent(&compact, &indent_unit(text));
    written.push('\n');
    if text.contains("\r\n") {
        written = written.replace('\n', "\r\n");
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| words("ai-apps-folder-write", &[]))?;
    }
    let staged = ibis_os::atomic_file::AtomicFile::new(path, written.as_bytes())
        .map_err(|_| words("ai-apps-file-write", &[]))?;
    let backup = if before.is_some() {
        let message = || words("ai-apps-backup-write", &[]);
        let (backup, mut file) = ibis_os::atomic_file::create_numbered(path, ".ibis-backup").map_err(|_| message())?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .inspect_err(|_| {
                let _ = fs::remove_file(&backup);
            })
            .map_err(|_| message())?;
        Some(backup)
    } else {
        None
    };
    // Recheck after staging/backup, including link swaps. An external writer
    // can still race the rename.
    #[cfg(test)]
    tests::before_final_check();
    let checked = read_file(path).and_then(|latest| {
        if latest == before {
            Ok(())
        } else {
            Err(words(CHANGED, &[]))
        }
    });
    if let Err(reason) = checked {
        if let Some(backup) = backup {
            fs::remove_file(backup).map_err(|_| words("ai-apps-backup-remove", &[("reason", &reason)]))?;
        }
        return Err(reason);
    }
    let written = if before.is_some() {
        staged.replace()
    } else {
        staged.create()
    };
    // A backup is kept only beside a change that was made.
    written.map_err(|_| {
        if let Some(backup) = backup {
            let _ = fs::remove_file(backup);
        }
        words("ai-apps-file-write", &[])
    })
}

/// The file's own indentation, two spaces when it has none yet.
fn indent_unit(text: &str) -> String {
    text.lines()
        .skip(1)
        .find_map(|line| {
            let unit: String = line.chars().take_while(|ch| *ch == ' ' || *ch == '\t').collect();
            (!unit.is_empty()).then_some(unit)
        })
        .unwrap_or_else(|| "  ".to_owned())
}

/// Pretty-print compact JSON without reordering or reparsing anything.
fn indent(compact: &str, unit: &str) -> String {
    let mut out = String::with_capacity(compact.len() * 2);
    let mut depth = 0usize;
    let (mut in_string, mut escaped) = (false, false);
    let mut chars = compact.chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&unit.repeat(depth));
    };
    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            match (escaped, ch) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                out.push(ch);
            }
            '{' | '[' => {
                out.push(ch);
                // Kept values carry their own spacing, as in `{ }`.
                while chars.next_if(|next| next.is_whitespace()).is_some() {}
                if matches!(chars.peek(), Some('}' | ']')) {
                    if let Some(close) = chars.next() {
                        out.push(close);
                    }
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(ch);
            }
            ',' => {
                out.push(ch);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            ch if ch.is_whitespace() => {}
            ch => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
#[path = "agent_apps_tests.rs"]
mod tests;
