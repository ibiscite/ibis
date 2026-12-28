//! Shared read-only MCP setup for Settings and `ibis agents`.
//! Client commands own their formats; JSON edits preserve other settings,
//! keep private backups and refuse changed files, links and non-JSON.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ibis_core::contract::settings::{
    SettingsAiAction, SettingsAiApp, SettingsAiChangeRequest, SettingsAiOperation, SettingsAiResult,
    SettingsCatalogueOption, SettingsGrantActor,
};
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};

/// The server every app is given, as the plugin ships it.
pub const COMMAND: &str = "ibis";
pub const ARGS: [&str; 2] = ["mcp", "--app-libraries"];
pub const GUIDE: &str = "https://ibiscite.org/setup";
const CHANGED: &str = "its settings changed while Ibis was working; nothing was written, so run the command again";

/// How an app keeps its MCP servers.
#[derive(Clone, Copy)]
enum Store {
    /// A JSON file with servers under `key`; `typed` entries carry `"type": "stdio"`,
    /// and `every_tool` ones `"tools": ["*"]`. Apps opened from the Dock or
    /// Start menu may not see the terminal's PATH, so `absolute` ones are given
    /// the full path of `ibis`.
    Json {
        file: fn(&Home) -> Option<PathBuf>,
        key: &'static str,
        typed: bool,
        every_tool: bool,
        absolute: bool,
    },
    /// A TOML file with servers under `[mcp_servers]`, edited keeping its
    /// comments and layout.
    Toml { file: fn(&Home) -> PathBuf },
    /// The app's own command adds and removes servers; its file is only read.
    /// `restore` adds an entry exactly as saved, given its JSON as the next
    /// argument, or as `-` with the JSON on standard input.
    Program {
        program: &'static str,
        add: &'static [&'static str],
        remove: &'static [&'static str],
        restore: &'static [&'static str],
        file: fn(&Home) -> PathBuf,
        read: fn(&str) -> Result<Value, String>,
    },
}

struct Client {
    id: &'static str,
    name: &'static str,
    store: Store,
    /// Whether the app is on this computer.
    found: fn(&Home) -> bool,
}

const CLIENTS: [Client; 11] = [
    Client {
        id: "claude-code",
        name: "Claude Code",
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
            restore: &["mcp", "add-json", "--scope", "user", "ibis"],
            file: Home::claude_settings,
            read: |text| json_servers(text, "mcpServers"),
        },
        found: |home| {
            home.client_program("claude").is_some() || home.claude_settings().is_file() || plugin_installed(home)
        },
    },
    Client {
        id: "claude-desktop",
        name: "Claude Desktop",
        store: Store::Json {
            file: Home::claude_desktop,
            key: "mcpServers",
            typed: false,
            every_tool: false,
            absolute: true,
        },
        found: |home| {
            home.app_config("Claude").is_some_and(|dir| dir.is_dir()) || home.packaged_claude().next().is_some()
        },
    },
    // The ChatGPT desktop app, the Codex command and its IDE extension share
    // one config.toml, so one entry serves them all.
    Client {
        id: "codex",
        name: "Codex and ChatGPT",
        store: Store::Toml {
            file: |home| home.codex().join("config.toml"),
        },
        found: |home| {
            home.on_path("codex")
                || home.codex().is_dir()
                || ["ChatGPT", "Codex"]
                    .iter()
                    .any(|app| home.app_config(app).is_some_and(|dir| dir.is_dir()))
        },
    },
    Client {
        id: "cursor",
        name: "Cursor",
        store: Store::Json {
            file: |home| Some(home.root.join(".cursor").join("mcp.json")),
            key: "mcpServers",
            typed: true,
            every_tool: false,
            absolute: false,
        },
        found: |home| home.root.join(".cursor").is_dir(),
    },
    // Copilot in VS Code, and the Copilot command, read the user's
    // mcp-config.json; the editor's own mcp.json is the deprecated format.
    Client {
        id: "vscode",
        name: "VS Code",
        store: Store::Json {
            file: |home| Some(home.copilot().join("mcp-config.json")),
            key: "mcpServers",
            typed: true,
            every_tool: true,
            absolute: false,
        },
        found: |home| home.app_config("Code").is_some_and(|dir| dir.join("User").is_dir()) || home.copilot().is_dir(),
    },
    Client {
        id: "gemini",
        name: "Gemini CLI",
        store: Store::Json {
            file: |home| Some(home.root.join(".gemini").join("settings.json")),
            key: "mcpServers",
            typed: false,
            every_tool: false,
            absolute: false,
        },
        // Antigravity keeps its settings in the same folder.
        found: |home| home.on_path("gemini") || home.root.join(".gemini/settings.json").is_file(),
    },
    // The app, its editor extensions and the `agy` command share one file.
    Client {
        id: "antigravity",
        name: "Google Antigravity",
        store: Store::Json {
            file: |home| Some(home.root.join(".gemini/config/mcp_config.json")),
            key: "mcpServers",
            typed: false,
            every_tool: false,
            absolute: true,
        },
        found: |home| {
            home.on_path("agy")
                || [".gemini/config", ".gemini/antigravity", ".gemini/antigravity-cli"]
                    .iter()
                    .any(|dir| home.root.join(dir).is_dir())
        },
    },
    // Windsurf's new name. The app and the `devin` command share one file.
    Client {
        id: "devin",
        name: "Devin Desktop",
        store: Store::Json {
            file: |home| home.dot_config("devin").map(|dir| dir.join("mcp_config.json")),
            key: "mcpServers",
            typed: false,
            every_tool: false,
            absolute: true,
        },
        found: |home| home.on_path("devin") || home.dot_config("devin").is_some_and(|dir| dir.is_dir()),
    },
    Client {
        id: "lm-studio",
        name: "LM Studio",
        store: Store::Json {
            file: |home| Some(home.root.join(".lmstudio").join("mcp.json")),
            key: "mcpServers",
            typed: false,
            every_tool: false,
            absolute: true,
        },
        found: |home| home.root.join(".lmstudio").is_dir(),
    },
    Client {
        id: "zed",
        name: "Zed",
        store: Store::Json {
            file: |home| home.dot_config("zed").map(|dir| dir.join("settings.json")),
            key: "context_servers",
            typed: false,
            every_tool: false,
            absolute: true,
        },
        found: |home| home.dot_config("zed").is_some_and(|dir| dir.is_dir()),
    },
    // Its editor extensions and the `cline` command share one file.
    Client {
        id: "cline",
        name: "Cline",
        store: Store::Json {
            file: |home| Some(home.root.join(".cline/data/settings/cline_mcp_settings.json")),
            key: "mcpServers",
            typed: false,
            every_tool: false,
            absolute: true,
        },
        found: |home| home.on_path("cline") || home.root.join(".cline").is_dir(),
    },
];

/// Where apps keep their settings, from the environment, so tests never touch real ones.
pub struct Home {
    pub root: PathBuf,
    /// macOS Application Support, Windows Roaming AppData or Linux XDG config.
    pub config: Option<PathBuf>,
    /// Where Windows keeps packaged apps' private files.
    pub packages: Option<PathBuf>,
    pub path: Vec<PathBuf>,
    pub program_dirs: Vec<PathBuf>,
    pub locks: Option<PathBuf>,
    pub claude_config_dir: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    pub copilot_home: Option<PathBuf>,
    /// The `ibis` connections name; None blocks the apps that need a full path.
    pub ibis: Option<IbisCommand>,
    /// The person's own home, which a test build leaves as it is.
    pub off_limits: bool,
}

/// The `ibis` an app's connection starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IbisCommand {
    /// A durable path, given only to apps that need a full path; the rest
    /// name `ibis` and find it on PATH.
    Installed(PathBuf),
    /// The Microsoft Store package's own alias, given to every app: PATH may
    /// not hold it, or may hold another package's `ibis`.
    Packaged(PathBuf),
}

impl Home {
    /// The app settings and Ibis command visible to this engine process.
    pub fn here() -> Option<Self> {
        let root = std::env::home_dir()?;
        let nix = nix_profiles(&root).collect::<Vec<_>>();
        let config = if cfg!(target_os = "macos") {
            Some(root.join("Library/Application Support"))
        } else if cfg!(windows) {
            absolute_env_path("APPDATA")
        } else {
            absolute_env_path("XDG_CONFIG_HOME").or_else(|| Some(root.join(".config")))
        };
        let mut home = Self {
            root,
            config,
            packages: absolute_env_path("LOCALAPPDATA").map(|dir| dir.join("Packages")),
            path: std::env::var_os("PATH")
                .map(|path| std::env::split_paths(&path).collect())
                .unwrap_or_default(),
            program_dirs: if cfg!(target_os = "macos") {
                ["/opt/homebrew/bin", "/usr/local/bin"]
                    .into_iter()
                    .map(PathBuf::from)
                    .chain(nix)
                    .collect()
            } else if cfg!(unix) {
                nix
            } else {
                Vec::new()
            },
            locks: crate::identity::cache_dir().map(|dir| dir.join("agent-app-locks")),
            claude_config_dir: absolute_env_path("CLAUDE_CONFIG_DIR"),
            codex_home: absolute_env_path("CODEX_HOME"),
            copilot_home: absolute_env_path("COPILOT_HOME"),
            ibis: None,
            off_limits: !ibis_os::paths::may_change_home(),
        };
        home.ibis = std::env::current_exe().ok().map(|path| home.installed_command(path));
        Some(home)
    }

    fn app_config(&self, app: &str) -> Option<PathBuf> {
        self.config.as_ref().map(|dir| dir.join(app))
    }

    /// The folder of an app that uses `~/.config` on the Mac too. Windows
    /// ignores the case of its name.
    fn dot_config(&self, app: &str) -> Option<PathBuf> {
        if cfg!(target_os = "macos") {
            Some(self.root.join(".config").join(app))
        } else {
            self.app_config(app)
        }
    }

    fn claude_settings(&self) -> PathBuf {
        self.claude_config_dir
            .as_ref()
            .unwrap_or(&self.root)
            .join(".claude.json")
    }

    /// Claude Desktop's settings file. Windows keeps a packaged app's own copy
    /// of a file it has written, and that app then never reads the usual one.
    /// Several packages with a copy give none: only one of them is in use.
    fn claude_desktop(&self) -> Option<PathBuf> {
        const FILE: &str = "claude_desktop_config.json";
        let mut own = self
            .packaged_claude()
            .map(|dir| dir.join(FILE))
            .filter(|path| path.exists());
        match (own.next(), own.next()) {
            (Some(_), Some(_)) => None,
            (Some(path), None) => Some(path),
            (None, _) => self.app_config("Claude").map(|dir| dir.join(FILE)),
        }
    }

    /// The private settings folders of Claude Desktop's Windows packages.
    fn packaged_claude(&self) -> impl Iterator<Item = PathBuf> {
        let packages = self.packages.as_ref().and_then(|dir| fs::read_dir(dir).ok());
        packages
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("Claude_"))
            .map(|entry| entry.path().join("LocalCache/Roaming/Claude"))
            .filter(|dir| dir.is_dir())
    }

    fn codex(&self) -> PathBuf {
        self.codex_home.clone().unwrap_or_else(|| self.root.join(".codex"))
    }

    fn copilot(&self) -> PathBuf {
        self.copilot_home.clone().unwrap_or_else(|| self.root.join(".copilot"))
    }

    pub fn find(&self, program: &str) -> Option<PathBuf> {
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
            .filter(|dir| dir.is_absolute())
            .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .find(|candidate| executable(candidate))
    }

    pub fn on_path(&self, program: &str) -> bool {
        self.find(program).is_some()
    }

    /// A daemon launched by the desktop can also find a user-installed Claude command.
    fn client_program(&self, program: &str) -> Option<PathBuf> {
        let user_dirs: &[&str] = if cfg!(unix) {
            &[".local/bin", ".claude/local"]
        } else {
            &[]
        };
        self.find(program).or_else(|| {
            user_dirs
                .iter()
                .map(|dir| self.root.join(dir))
                .chain(self.program_dirs.iter().cloned())
                .map(|dir| dir.join(program))
                .find(|path| executable(path))
        })
    }

    fn installed_command(&self, path: PathBuf) -> IbisCommand {
        #[cfg(windows)]
        if path
            .components()
            .any(|part| part.as_os_str().eq_ignore_ascii_case("WindowsApps"))
            && let Some(local) = absolute_env_path("LOCALAPPDATA")
        {
            return IbisCommand::Packaged(local.join("Microsoft/WindowsApps/ibis.exe"));
        }
        // Use a stable alias if PATH, or a Nix profile, leads to this same installation.
        let alias = self
            .find(COMMAND)
            .into_iter()
            .chain(self.program_dirs.iter().map(|dir| dir.join(COMMAND)))
            .find(|candidate| {
                durable(candidate)
                    && fs::canonicalize(&path)
                        .is_ok_and(|exe| fs::canonicalize(candidate).is_ok_and(|other| other == exe))
            });
        IbisCommand::Installed(alias.unwrap_or(path))
    }
}

fn absolute_env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// The profile folders Nix links installed programs into, system-wide
/// (NixOS, nix-darwin), per user, and for `nix profile`. Each keeps its
/// path when Nix updates the program.
fn nix_profiles(home: &Path) -> impl Iterator<Item = PathBuf> {
    let user = std::env::var("USER")
        .ok()
        .filter(|user| !user.is_empty() && !user.contains('/'));
    [Some(PathBuf::from("/run/current-system/sw/bin"))]
        .into_iter()
        .chain([user.map(|user| PathBuf::from(format!("/etc/profiles/per-user/{user}/bin")))])
        .chain([
            Some(home.join(".nix-profile/bin")),
            Some(home.join(".local/state/nix/profile/bin")),
        ])
        .flatten()
}

fn durable(path: &Path) -> bool {
    path.is_absolute()
        && path.to_str().is_some()
        // Nix removes an older store path once nothing refers to it.
        && !path.starts_with("/nix/store")
        && !(cfg!(target_os = "macos")
            && (path.starts_with("/Volumes") || path.components().any(|part| part.as_os_str() == "AppTranslocation")))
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

/// The app bundle a command runs from, such as `/Applications/Ibis.app`,
/// following a link such as `/usr/local/bin/ibis` into it.
fn app_bundle(path: &Path) -> Option<PathBuf> {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    real.ancestors()
        .find(|part| part.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("app")))
        .map(Path::to_path_buf)
}

/// A command inside another copy of the app, such as an old `Ibis Nightly.app`
/// left behind after a rename: Repair points it at the app running now.
fn other_app(path: &Path, home: &Home) -> bool {
    let Some(IbisCommand::Installed(current)) = &home.ibis else {
        return false;
    };
    match (app_bundle(path), app_bundle(current)) {
        (Some(entry), Some(running)) => entry != running,
        _ => false,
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

/// Recognise the launch arguments Ibis writes so a permission change cannot
/// replace a connection configured to run another command.
fn ours(entry: &Value) -> bool {
    entry["command"]
        .as_str()
        .map(Path::new)
        .and_then(Path::file_stem)
        .is_some_and(|stem| stem.eq_ignore_ascii_case(COMMAND))
        && recognized_args(&entry["args"])
        && entry.as_object().is_some_and(|fields| {
            fields.iter().all(|(name, value)| match name.as_str() {
                "command" | "args" => true,
                "type" => value == "stdio",
                "tools" => value == &json!(["*"]),
                "env" => value.as_object().is_some_and(serde_json::Map::is_empty),
                _ => false,
            })
        })
}

fn recognized_args(args: &Value) -> bool {
    let Some(args) = args.as_array() else { return false };
    let Some((head, rest)) = args.split_at_checked(ARGS.len()) else {
        return false;
    };
    if !head.iter().zip(ARGS).all(|(value, wanted)| value == wanted) {
        return false;
    }
    match rest {
        [] => true,
        [flag, app] => flag == "--settings-client" && app.as_str().is_some_and(|app| ids().any(|id| id == app)),
        _ => false,
    }
}

fn connection_args(app: &str) -> Vec<&str> {
    let mut args = ARGS.to_vec();
    args.extend(["--settings-client", app]);
    args
}

fn entry(typed: bool, every_tool: bool, command: &str, args: &[&str]) -> String {
    let args = json!(args);
    let kind = if typed { "\"type\":\"stdio\"," } else { "" };
    let tools = if every_tool { ",\"tools\":[\"*\"]" } else { "" };
    let command = Value::String(command.to_owned());
    format!("{{{kind}\"command\":{command},\"args\":{args}{tools}}}")
}

/// The entry as a TOML table, as `toml_entry` writes it.
fn toml_text(command: &str, args: &[&str]) -> String {
    let args = args
        .iter()
        .map(|arg| format!("\"{arg}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "[mcp_servers.ibis]\ncommand = {}\nargs = [{args}]",
        Value::String(command.to_owned())
    )
}

/// The servers in an app's own settings file; `Null` when it has none yet.
fn json_servers(text: &str, key: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "its settings file can't be read as JSON".to_owned())?;
    Ok(value.get(key).cloned().unwrap_or(Value::Null))
}

fn toml_servers(text: &str) -> Result<Value, String> {
    let table: toml::Table = toml::from_str(text).map_err(|_| "its config.toml can't be read".to_owned())?;
    match table.get("mcp_servers") {
        None => Ok(Value::Null),
        Some(toml::Value::Table(servers)) => {
            serde_json::to_value(servers).map_err(|_| "its config.toml can't be read".to_owned())
        }
        Some(_) => Err("its mcp_servers setting is not a table".to_owned()),
    }
}

fn read_file(path: &Path) -> Result<Option<String>, String> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unreadable(&error)),
        Ok(meta) if meta.file_type().is_symlink() => Err("its settings file is a link, so Ibis leaves it alone".into()),
        Ok(meta) if !meta.is_file() => Err("its settings file is not a regular file".into()),
        Ok(_) => fs::read_to_string(path).map(Some).map_err(|error| match error.kind() {
            std::io::ErrorKind::InvalidData => "its settings file can't be read as text".into(),
            _ => unreadable(&error),
        }),
    }
}

fn unreadable(error: &std::io::Error) -> String {
    because("its settings file can't be read", None, error)
}

fn plugin_installed(home: &Home) -> bool {
    let path = home
        .claude_config_dir
        .clone()
        .unwrap_or_else(|| home.root.join(".claude"))
        .join("plugins")
        .join("installed_plugins.json");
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
        Store::Json { file, key, .. } => {
            let Some(path) = file(home) else {
                return Found::Blocked("Ibis can't tell which settings file it reads".into());
            };
            match read_file(&path) {
                Err(reason) => return Found::Blocked(reason),
                Ok(None) => return Found::Missing,
                Ok(Some(text)) if text.trim().is_empty() => return Found::Missing,
                Ok(Some(text)) if key == "context_servers" => match jsonc::servers(&text, key) {
                    Ok(servers) => servers,
                    Err(reason) => return Found::Blocked(reason),
                },
                Ok(Some(text)) => match json_settings(&text, key) {
                    Ok((_, servers)) => json!(servers),
                    Err(reason) => return Found::Blocked(reason),
                },
            }
        }
        Store::Toml { file } => match read_file(&file(home)) {
            Err(reason) => return Found::Blocked(reason),
            Ok(None) => return Found::Missing,
            Ok(Some(text)) => match toml_servers(&text) {
                Ok(servers) => servers,
                Err(reason) => return Found::Blocked(reason),
            },
        },
        Store::Program { file, read, .. } => {
            // Only read, so a linked dotfile is fine; the app's own command writes it.
            let servers = match fs::read_to_string(file(home)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Null,
                Err(error) => return Found::Blocked(unreadable(&error)),
                Ok(text) => match read(&text) {
                    Ok(servers) => servers,
                    Err(reason) => return Found::Blocked(reason),
                },
            };
            if servers.get(COMMAND).is_none() && client.id == "claude-code" && plugin_installed(home) {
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
                        !durable(path) || !executable(path) || other_app(path, home)
                    } else {
                        client.needs_full_path()
                            || path != Path::new(COMMAND)
                            || (home.ibis.is_some() && !home.on_path(COMMAND))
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

/// A connection's state; the same observation feeds Settings and the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AgentAppState {
    Connected,
    NotConnected,
    Stale,
    Different,
    Blocked,
    Plugin,
}

/// One app's immutable plan. Only this module can construct a plan or choose its file.
#[derive(Clone, Serialize, schemars::JsonSchema)]
pub struct AgentApp {
    pub id: &'static str,
    pub name: &'static str,
    pub found: bool,
    pub state: AgentAppState,
    /// Pins the entry and proposed command shown in this observation.
    pub revision: ibis_core::contract::Fingerprint,
    /// The terminal's status detail, or the reason an app is blocked.
    pub detail: String,
    /// The redacted before/after entry, also used by the terminal's replacement question.
    pub diff: Option<String>,
    pub needs_command: bool,
    pub ibis_on_path: bool,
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
    /// What Settings may show of a failure: the reason, without the
    /// setup guide or a replaced entry’s private settings.
    #[serde(skip)]
    shown: Option<String>,
    /// What became of the entry a failed replacement took out.
    #[serde(skip)]
    previous: Option<Previous>,
}

impl Change {
    fn new(outcome: Outcome, detail: String) -> Self {
        Self {
            outcome,
            detail,
            shown: None,
            previous: None,
        }
    }

    fn off_limits() -> Self {
        let reason =
            "this is a test build of Ibis, so it leaves your AI apps alone; set IBIS_OWN_LIBRARY=1 to change them";
        Self::failed(reason.to_owned().into(), false)
    }

    /// A client can echo private arguments to stderr. Report only the failed step.
    fn failed(failure: Failure, guide: bool) -> Self {
        let previous = match &failure.previous {
            None => String::new(),
            Some(Previous::Restored) => ". The previous Ibis connection was put back".into(),
            Some(Previous::Lost { copy, command }) => format!(
                ". The previous Ibis connection was removed and could not be put back. A copy is in {copy}; add it back with: {command}"
            ),
        };
        let guide = if guide {
            format!(". Set it up by hand: {GUIDE}")
        } else {
            String::new()
        };
        Self {
            outcome: Outcome::Failed,
            detail: format!("{}{previous}{guide}", failure.reason),
            shown: Some(failure.reason),
            previous: failure.previous,
        }
    }
}

#[derive(Debug)]
struct Failure {
    reason: String,
    previous: Option<Previous>,
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self { reason, previous: None }
    }
}

/// A replaced entry after its replacement failed.
#[derive(Debug, Clone, PartialEq)]
enum Previous {
    /// The app has it again.
    Restored,
    /// Only the local private copy holds the old entry.
    Lost { copy: String, command: String },
}

/// A short, translated reason for a file error. It never carries a path or
/// the file's contents, only the kind of failure or the system's error number.
fn cause(path: Option<&Path>, error: &std::io::Error) -> Option<String> {
    use std::io::ErrorKind::*;
    let id = match error.kind() {
        // A read-only file is refused before the folder is asked.
        PermissionDenied
            if path.is_some_and(|path| fs::metadata(path).is_ok_and(|meta| meta.permissions().readonly())) =>
        {
            "ai-apps-cause-read-only"
        }
        PermissionDenied => "ai-apps-cause-permission",
        ReadOnlyFilesystem => "ai-apps-cause-read-only-disk",
        WouldBlock | ResourceBusy => "ai-apps-cause-in-use",
        StorageFull | QuotaExceeded => "ai-apps-cause-full",
        // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
        _ if cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)) => "ai-apps-cause-in-use",
        _ => {
            let code = error.raw_os_error()?.to_string();
            return Some(crate::catalogue::say(None, "ai-apps-cause-system", &[("code", &code)]));
        }
    };
    Some(crate::catalogue::say(None, id, &[]))
}

/// `what` failed, with its short reason when one is known.
fn because(what: &str, path: Option<&Path>, error: &std::io::Error) -> String {
    match cause(path, error) {
        Some(cause) => format!("{what} ({cause})"),
        None => what.to_owned(),
    }
}

impl Client {
    fn needs_full_path(&self) -> bool {
        matches!(self.store, Store::Json { absolute: true, .. })
    }

    fn location(&self, home: &Home) -> Option<PathBuf> {
        match self.store {
            Store::Json { file, .. } => file(home),
            Store::Toml { file } | Store::Program { file, .. } => Some(file(home)),
        }
    }

    fn program(&self, home: &Home) -> Option<PathBuf> {
        match self.store {
            Store::Program { program, .. } => home.client_program(program),
            _ => None,
        }
    }
}

fn command_for(home: &Home, absolute: bool) -> String {
    match &home.ibis {
        Some(IbisCommand::Packaged(path)) => path.to_string_lossy().into_owned(),
        Some(IbisCommand::Installed(path)) if absolute || home.find(COMMAND).as_deref() != Some(path) => {
            path.to_string_lossy().into_owned()
        }
        _ => COMMAND.to_owned(),
    }
}

fn command(client: &Client, home: &Home) -> String {
    command_for(home, client.needs_full_path())
}

/// The entry setup writes, as JSON: what status and replacement show.
fn wanted(client: &Client, home: &Home) -> String {
    let args = connection_args(client.id);
    match client.store {
        Store::Json { typed, every_tool, .. } => entry(typed, every_tool, &command(client, home), &args),
        _ => entry(false, false, &command(client, home), &args),
    }
}

/// The setup options are available even before the apps are installed.
pub(crate) fn setup_clients() -> Vec<SettingsCatalogueOption> {
    CLIENTS
        .iter()
        .map(|client| SettingsCatalogueOption {
            id: client.id.to_owned(),
            label: client.name.to_owned(),
        })
        .collect()
}

/// Produce only the text the person can paste, without reading or editing any
/// client settings. GUI clients get the same absolute Ibis command as setup.
pub(crate) fn setup_for(home: &Home, id: &str) -> Result<String, EngineError> {
    let client = CLIENTS
        .iter()
        .find(|client| client.id == id)
        .ok_or(ErrorCode::BadInput)?;
    if missing_full_path(client, home) {
        return Err(ErrorCode::SourceUnavailable.into());
    }
    let args = connection_args(client.id);
    let command = command(client, home);
    Ok(match client.store {
        Store::Json { key, .. } => {
            let entry: Value = serde_json::from_str(&wanted(client, home)).map_err(|_| ErrorCode::Internal)?;
            serde_json::to_string_pretty(&json!({ key: {"ibis": entry} })).map_err(|_| ErrorCode::Internal)?
        }
        Store::Toml { .. } => toml_text(&command, &args),
        Store::Program { program, add, .. } => std::iter::once(program)
            .chain(add_args(add, &command, &args))
            .map(shell_argument)
            .collect::<Vec<_>>()
            .join(" "),
    })
}

fn shell_argument(argument: &str) -> String {
    if !argument.is_empty()
        && argument
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_./".contains(&byte))
    {
        return argument.to_owned();
    }
    let escaped = if cfg!(windows) {
        argument.replace('\'', "''")
    } else {
        argument.replace('\'', "'\"'\"'")
    };
    format!("'{escaped}'")
}

/// Where setup writes and what, in the app's own terms, so a person sees it
/// before anything changes.
fn preview(client: &Client, home: &Home) -> String {
    let args = connection_args(client.id);
    let command = command(client, home);
    match client.store {
        Store::Json { file, key, .. } => match file(home) {
            Some(path) => format!(
                "in {}, under \"{key}\": \"ibis\": {}",
                path.display(),
                wanted(client, home)
            ),
            None => "Ibis can't tell which settings file it reads".into(),
        },
        Store::Toml { file } => format!("in {}:\n{}", file(home).display(), toml_text(&command, &args)),
        Store::Program { program, add, .. } => {
            let args = add_args(add, &command, &args)
                .into_iter()
                .map(shell_argument)
                .collect::<Vec<_>>();
            format!("runs: {program} {}", args.join(" "))
        }
    }
}

/// Where removal takes the entry out, in the app's own terms.
fn removal(client: &Client, home: &Home) -> String {
    match client.store {
        Store::Json { file, key, .. } => file(home).map_or_else(
            || "Ibis can't tell which settings file it reads".into(),
            |path| format!("from {}, under \"{key}\": \"ibis\"", path.display()),
        ),
        Store::Toml { file } => format!("from {}: [mcp_servers.ibis]", file(home).display()),
        Store::Program { program, remove, .. } => format!("runs: {program} {}", remove.join(" ")),
    }
}

/// An app's own add command, naming the command its connection starts.
fn add_args<'a>(add: &'a [&'a str], command: &'a str, args: &[&'a str]) -> Vec<&'a str> {
    let command_start = add
        .iter()
        .position(|arg| *arg == "--")
        .map_or(add.len(), |separator| separator + 1);
    let mut command_args = add[..command_start].to_vec();
    command_args.push(command);
    command_args.extend_from_slice(args);
    command_args
}

fn missing_full_path(client: &Client, home: &Home) -> bool {
    matches!(&home.ibis, Some(IbisCommand::Installed(path)) if !durable(path))
        || (client.needs_full_path() && home.ibis.is_none())
}

// The previous command, arguments, environment and headers can all contain
// credentials. Only show the recognized command and the proposed new entry.
fn previous_command(entry: &Value) -> Value {
    if entry["command"] == COMMAND {
        json!({"command":COMMAND,"args":["…"]})
    } else {
        json!("…")
    }
}

fn observe(client: &'static Client, home: &Home) -> AgentApp {
    let planned = state(client, home);
    let (state, detail) = match (&planned, client.store) {
        (Found::Connected(_), _) => (AgentAppState::Connected, String::new()),
        (Found::Plugin, _) => (AgentAppState::Plugin, "through the Ibis plugin".into()),
        (Found::Missing | Found::Stale(_) | Found::Different(_), _) if missing_full_path(client, home) => {
            (AgentAppState::Blocked, "Install the ibis command first".into())
        }
        (Found::Missing, _) => (AgentAppState::NotConnected, "run: ibis agents setup".into()),
        (Found::Stale(_), _) => (
            AgentAppState::Stale,
            "its ibis command needs a usable full path; run: ibis agents setup".into(),
        ),
        (Found::Different(entry), _) => (
            AgentAppState::Different,
            format!("its ibis entry is {}", previous_command(entry)),
        ),
        (Found::Blocked(reason), _) => (AgentAppState::Blocked, reason.clone()),
    };
    let wanted = wanted(client, home);
    let diff = match &planned {
        Found::Different(old) | Found::Stale(old) => {
            Some(format!("- \"ibis\": {}\n+ \"ibis\": {wanted}", previous_command(old)))
        }
        _ => None,
    };
    let found = (client.found)(home);
    let location = client.location(home);
    let program = client.program(home);
    let revision = Fingerprint::of_bytes(
        json!([
            client.id,
            location.as_ref().map(|path| path.as_os_str().as_encoded_bytes()),
            program.as_ref().map(|path| path.as_os_str().as_encoded_bytes()),
            planned,
            wanted,
            found
        ])
        .to_string()
        .as_bytes(),
    );
    AgentApp {
        revision,
        id: client.id,
        name: client.name,
        found,
        state,
        detail,
        diff,
        needs_command: command(client, home) == COMMAND,
        ibis_on_path: home.on_path(COMMAND),
        client,
        planned,
    }
}

fn settings_app(home: &Home, app: &AgentApp) -> SettingsAiApp {
    use AgentAppState::*;
    use SettingsAiOperation::{Connect, Remove};
    let program = matches!(app.client.store, Store::Program { .. });
    let program_missing = program && app.client.program(home).is_none();
    let (status, action) = match app.state {
        Blocked => (
            if matches!(app.planned, Found::Blocked(_)) {
                app.detail.clone()
            } else {
                crate::catalogue::say(None, "ai-apps-command-needed", &[])
            },
            None,
        ),
        Plugin => (crate::catalogue::say(None, "ai-apps-plugin", &[]), None),
        Connected if program_missing => (crate::catalogue::say(None, "ai-apps-claude-connected", &[]), None),
        _ if program_missing => (crate::catalogue::say(None, "ai-apps-claude-command-missing", &[]), None),
        Different if program => (
            crate::catalogue::say(None, "ai-apps-claude-replace", &[]),
            Some((Connect, "ai-apps-replace")),
        ),
        Connected => (
            crate::catalogue::say(None, "ai-apps-connected", &[]),
            Some((Remove, "ai-apps-disconnect")),
        ),
        NotConnected => (
            crate::catalogue::say(None, "ai-apps-not-connected", &[]),
            Some((Connect, "picker-apply")),
        ),
        Stale => (
            crate::catalogue::say(None, "ai-apps-stale", &[]),
            Some((Connect, "ai-apps-repair")),
        ),
        Different => (
            crate::catalogue::say(None, "ai-apps-different", &[]),
            Some((Connect, "ai-apps-replace")),
        ),
    };
    let connected = matches!(app.state, Connected | Plugin);
    let request = |operation, label| SettingsAiAction {
        label: crate::catalogue::say(None, label, &[]),
        request: SettingsAiChangeRequest {
            app: app.id.to_owned(),
            operation,
            revision: app.revision.clone(),
        },
    };
    let preview = match action {
        Some((Connect, _)) => setup_for(home, app.id).ok().map(|proposed| match app.planned.entry() {
            Some(old) => format!("- {}\n+ {proposed}", previous_command(old)),
            None => proposed,
        }),
        _ => None,
    };
    SettingsAiApp {
        connected,
        config: app
            .client
            .location(home)
            .map(|path| path.to_string_lossy().into_owned()),
        adding_enabled: true,
        search_enabled: connected,
        managed: app.state == Plugin || managed(&app.planned, app.id),
        activity: Vec::new(),
        search_grant: None,
        outputs_grant: None,
        outputs_enabled: false,
        edit_library: None,
        edit_grant: None,
        highlights_grant: None,
        highlights_enabled: false,
        libraries: Vec::new(),
        id: app.id.to_owned(),
        name: app.name.to_owned(),
        status,
        preview,
        action: action.map(|(operation, label)| request(operation, label)),
    }
}

fn visible(app: &AgentApp) -> bool {
    app.found || app.planned.entry().is_some() || app.planned == Found::Plugin
}

/// Whether pausing AI access would stop anything: an app here has Ibis set up.
pub(crate) fn any_connected() -> bool {
    Home::here().is_some_and(|home| settings(&home).apps.iter().any(|app| app.connected))
}

pub(crate) fn settings(home: &Home) -> SettingsAiResult {
    let apps = list(home)
        .iter()
        .filter(|app| visible(app))
        .map(|app| settings_app(home, app))
        .collect();
    // GUI clients may have a different PATH even when Ibis has one.
    let setup = match &home.ibis {
        Some(IbisCommand::Installed(path)) if durable(path) => {
            Some(entry(false, false, &command_for(home, true), &ARGS))
        }
        Some(IbisCommand::Packaged(path)) => Some(entry(false, false, &path.to_string_lossy(), &ARGS)),
        _ => None,
    }
    .map(|entry| format!(r#"{{"mcpServers":{{"ibis":{entry}}}}}"#));
    SettingsAiResult {
        apps,
        setup,
        outcome: None,
        reveal: crate::catalogue::say(None, "ai-apps-reveal-config", &[]),
        search: crate::catalogue::say(None, "ai-apps-search-and-cite", &[]),
        online: crate::catalogue::say(None, "ai-apps-online", &[]),
        attachments: crate::catalogue::say(None, "ai-apps-attachments", &[]),
        allow_once: crate::catalogue::say(None, "ai-apps-allow-once", &[]),
        remember: crate::catalogue::say(None, "ai-apps-remember", &[]),
        off: crate::catalogue::say(None, "settings-permission-off", &[]),
        connect_for_controls: crate::catalogue::say(None, "ai-apps-connect-for-controls", &[]),
        recent: crate::catalogue::say(None, "ai-apps-recent", &[]),
        clear: crate::catalogue::say(None, "settings-clear-button", &[]),
        queries: crate::catalogue::say(None, "ai-apps-log-queries", &[]),
        manual_adding: true,
        manual_highlights: false,
        log_queries: false,
        paused: false,
        libraries: Vec::new(),
    }
}

pub(crate) fn change_settings(
    home: &Home,
    settings_path: &Path,
    request: SettingsAiChangeRequest,
) -> Result<SettingsAiResult, EngineError> {
    let client = CLIENTS
        .iter()
        .find(|client| client.id == request.app)
        .ok_or(ErrorCode::BadInput)?;
    // A second window may change the same row while the first one is waiting.
    static CHANGE: Mutex<()> = Mutex::new(());
    let _change = CHANGE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let app = observe(client, home);
    let shown = settings_app(home, &app);
    let allowed = shown
        .action
        .is_some_and(|action| action.request.operation == request.operation);
    let outcome = if !visible(&app) || app.revision != request.revision {
        crate::catalogue::say(None, "ai-apps-changed", &[])
    } else if !allowed {
        crate::catalogue::say(None, "ai-apps-action-unavailable", &[])
    } else {
        let (change, notice) = app.apply(
            home,
            settings_path,
            request.operation,
            true,
            SettingsGrantActor::Settings,
        );
        notice.unwrap_or_else(|| match change.outcome {
            Outcome::Connected | Outcome::Replaced => {
                crate::catalogue::say(None, "ai-apps-connected-outcome", &[("app", app.name)])
            }
            Outcome::Removed => crate::catalogue::say(None, "ai-apps-removed-outcome", &[("app", app.name)]),
            _ if change.detail == CHANGED => crate::catalogue::say(None, "ai-apps-changed", &[]),
            _ if change.detail.is_empty() => crate::catalogue::say(None, "ai-apps-failed", &[]),
            _ => {
                let guide = format!(". Set it up by hand: {GUIDE}");
                let detail = change.shown.as_deref().unwrap_or(&change.detail);
                let detail = detail.strip_suffix(&guide).unwrap_or(detail);
                // Name the private copy, never the entry: it can hold the old server's private settings.
                match &change.previous {
                    None => crate::catalogue::say(None, "ai-apps-failed-detail", &[("detail", detail)]),
                    Some(Previous::Restored) => crate::catalogue::say(
                        None,
                        "ai-apps-previous-restored",
                        &[("app", app.name), ("detail", detail)],
                    ),
                    Some(Previous::Lost { copy, command }) => crate::catalogue::say(
                        None,
                        "ai-apps-previous-lost",
                        &[
                            ("app", app.name),
                            ("copy", copy),
                            ("command", command),
                            ("detail", detail),
                        ],
                    ),
                }
            }
        })
    };
    Ok(SettingsAiResult {
        outcome: Some(outcome),
        ..settings(home)
    })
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
                chosen.contains(&client.id)
            }
        })
        .map(|client| observe(client, home))
        .collect()
}

/// Supported IDs for command-line validation, from the same client table.
pub fn ids() -> impl Iterator<Item = &'static str> {
    CLIENTS.iter().map(|client| client.id)
}

pub fn label(id: &str) -> Option<&'static str> {
    CLIENTS.iter().find(|client| client.id == id).map(|client| client.name)
}

fn managed(found: &Found, id: &str) -> bool {
    found
        .entry()
        .and_then(|entry| entry["args"].as_array())
        .is_some_and(|args| args.windows(2).any(|arg| arg[0] == "--settings-client" && arg[1] == id))
}

impl AgentApp {
    /// What setup or removal would write, and where, for a person to read first.
    pub fn plan_text(&self, home: &Home, setup: bool) -> String {
        if setup {
            preview(self.client, home)
        } else {
            removal(self.client, home)
        }
    }

    pub fn would_change(&self, setup: bool) -> bool {
        if setup && self.state == AgentAppState::Blocked {
            return false;
        }
        match self.planned {
            Found::Missing | Found::Different(_) => setup,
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
        };
        Change::new(outcome, self.detail.clone())
    }

    /// Revoke before touching a live client's config. Both front ends
    /// restore grants only if removal failed, and grant only after setup.
    pub fn apply(
        &self,
        home: &Home,
        settings: &Path,
        operation: SettingsAiOperation,
        replace: bool,
        by: SettingsGrantActor,
    ) -> (Change, Option<String>) {
        use crate::settings::agent_access::{note_connection, restore_grants};
        let notice = |key| crate::catalogue::say(None, key, &[("app", self.name)]);
        match operation {
            SettingsAiOperation::Connect => {
                let change = self.connect(home, true, false, replace);
                let failed = matches!(change.outcome, Outcome::Connected | Outcome::Replaced)
                    && self.would_change(true)
                    && note_connection(settings, self.id, true, by).is_err();
                (change, failed.then(|| notice("ai-apps-connected-unrecorded")))
            }
            SettingsAiOperation::Remove if !self.would_change(false) => (self.disconnect(home, true, false), None),
            SettingsAiOperation::Remove => {
                let Ok(before) = note_connection(settings, self.id, false, by) else {
                    return (
                        Change::new(Outcome::Failed, String::new()),
                        Some(notice("ai-apps-unrecorded")),
                    );
                };
                let change = self.disconnect(home, true, false);
                let failed = change.outcome != Outcome::Removed && restore_grants(settings, self.id, before).is_err();
                (change, failed.then(|| notice("ai-apps-permissions-off")))
            }
        }
    }

    /// Replacement is explicit; operations never prompt.
    pub fn connect(&self, home: &Home, write: bool, dry_run: bool, replace: bool) -> Change {
        if write && home.off_limits {
            return Change::off_limits();
        }
        let client = self.client;
        let planned = &self.planned;
        let replacing = match planned {
            Found::Connected(_) => return Change::new(Outcome::Connected, "already connected".into()),
            Found::Plugin => {
                return Change::new(
                    Outcome::Connected,
                    "the Ibis plugin already connects it; nothing added, so it isn't there twice".into(),
                );
            }
            Found::Blocked(reason) => {
                return Change::new(Outcome::Blocked, format!("{reason}. Set it up by hand: {GUIDE}"));
            }
            Found::Missing => None,
            Found::Different(old) | Found::Stale(old) => Some(old),
        };
        if missing_full_path(client, home) {
            return Change::new(Outcome::Blocked, "Install the ibis command first".into());
        }
        let wanted = wanted(client, home);
        let args = connection_args(client.id);
        let diff = self.diff.as_deref();
        if dry_run {
            return match diff {
                Some(diff) => Change::new(Outcome::WouldReplace, format!("{}\n{diff}", preview(client, home))),
                None => Change::new(Outcome::WouldConnect, preview(client, home)),
            };
        }
        if !write {
            return Change::new(Outcome::Unchanged, String::new());
        }
        if let Some(diff) = diff
            && matches!(planned, Found::Different(_))
            && !replace
        {
            return Change::new(
                Outcome::Kept,
                format!("its own ibis entry was kept; replace it with --replace\n{diff}"),
            );
        }
        if state(client, home) != *planned {
            return Change::new(Outcome::Failed, CHANGED.into());
        }
        let done = match client.store {
            Store::Json { file, key, .. } => file(home)
                .ok_or_else(|| "Ibis can't tell which settings file it reads".to_owned())
                .and_then(|path| edit_json(home, &path, key, planned.entry(), Some(wanted)))
                .map_err(Failure::from),
            Store::Toml { file } => edit_toml(
                home,
                &file(home),
                planned.entry(),
                Some((&command(client, home), &args)),
            )
            .map_err(Failure::from),
            Store::Program { program, add, .. } => {
                let command = command(client, home);
                let add = add_args(add, &command, &args);
                match replacing {
                    None => run_program(home, program, &add, None),
                    Some(old) => replace_program(client, home, &add, old),
                }
            }
        };
        match (done, replacing) {
            (Ok(()), Some(_)) => Change::new(Outcome::Replaced, diff.unwrap_or_default().to_owned()),
            (Ok(()), None) => Change::new(Outcome::Connected, "added; start a new session in the app".into()),
            (Err(failure), _) if failure.reason == CHANGED => Change::new(Outcome::Failed, failure.reason),
            (Err(failure), _) => Change::failed(failure, true),
        }
    }

    /// Remove only the entry setup owns, after rechecking the plan.
    pub fn disconnect(&self, home: &Home, write: bool, dry_run: bool) -> Change {
        if write && home.off_limits {
            return Change::off_limits();
        }
        let client = self.client;
        let planned = &self.planned;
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
                    format!(
                        "its ibis entry is not the one setup adds, so it was kept: {}",
                        previous_command(old)
                    ),
                );
            }
            Found::Blocked(reason) => return Change::new(Outcome::Blocked, reason.clone()),
            Found::Connected(_) | Found::Stale(_) => {}
        }
        if dry_run {
            return Change::new(Outcome::WouldRemove, removal(client, home));
        }
        if !write {
            return Change::new(Outcome::Unchanged, String::new());
        }
        if state(client, home) != *planned {
            return Change::new(Outcome::Failed, CHANGED.into());
        }
        let done = match client.store {
            Store::Json { file, key, .. } => file(home)
                .ok_or_else(|| "Ibis can't tell which settings file it reads".to_owned())
                .and_then(|path| edit_json(home, &path, key, planned.entry(), None))
                .map_err(Failure::from),
            Store::Toml { file } => edit_toml(home, &file(home), planned.entry(), None).map_err(Failure::from),
            Store::Program { program, remove, .. } => run_program(home, program, remove, None),
        };
        match done {
            Ok(()) => Change::new(Outcome::Removed, String::new()),
            Err(failure) => Change::failed(failure, false),
        }
    }
}

/// The app's own command adds a server only under a free name, so replacing
/// takes `old` out first. A private copy of it is kept beside the app's
/// settings until the new entry is in; if that fails, `old` is put back, and
/// the copy is kept only if that fails too.
fn replace_program(client: &Client, home: &Home, add: &[&str], old: &Value) -> Result<(), Failure> {
    let Store::Program {
        program,
        remove,
        restore,
        file,
        ..
    } = client.store
    else {
        return Err("the app's own command could not be used".to_owned().into());
    };
    let entry = serde_json::to_string(old).map_err(|_| "its previous connection could not be read".to_owned())?;
    let unsaved = |error: std::io::Error| {
        format!(
            "{}; nothing was changed",
            because("a copy of its previous connection could not be saved", None, &error)
        )
    };
    let (copy, mut saved) = ibis_os::atomic_file::create_numbered(&file(home), ".ibis-entry").map_err(unsaved)?;
    saved
        .write_all(format!("{entry}\n").as_bytes())
        .and_then(|()| saved.sync_all())
        .inspect_err(|_| {
            let _ = fs::remove_file(&copy);
        })
        .map_err(unsaved)?;
    drop(saved);
    let Err(mut failure) =
        run_program(home, program, remove, None).and_then(|()| run_program(home, program, add, None))
    else {
        let _ = fs::remove_file(&copy);
        return Ok(());
    };
    // An exit status can't say how far a failed or stopped command got.
    let after = state(client, home);
    let restored = match &after {
        Found::Connected(_) => {
            let _ = fs::remove_file(&copy);
            return Ok(());
        }
        found if found.entry() == Some(old) => {
            // Nothing was taken out.
            let _ = fs::remove_file(&copy);
            return Err(failure);
        }
        Found::Missing | Found::Plugin => {
            // On standard input, so the entry's private settings never show in a process list.
            let mut args = restore.to_vec();
            args.push("-");
            run_program(home, program, &args, Some(entry.as_bytes())).is_ok() && state(client, home).entry().is_some()
        }
        _ => false,
    };
    failure.previous = Some(if restored {
        let _ = fs::remove_file(&copy);
        Previous::Restored
    } else {
        let path = copy.to_string_lossy();
        Previous::Lost {
            command: if cfg!(windows) {
                format!(
                    "Get-Content -Raw -Encoding UTF8 -LiteralPath {} | {program} {} -",
                    shell_argument(&path),
                    restore.join(" ")
                )
            } else {
                format!("{program} {} - < {}", restore.join(" "), shell_argument(&path))
            },
            copy: path.into_owned(),
        }
    });
    Err(failure)
}

/// Run the app’s setup command. Keep private configuration on stdin.
fn run_program(home: &Home, program: &str, args: &[&str], input: Option<&[u8]>) -> Result<(), Failure> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let path = home
        .client_program(program)
        .ok_or_else(|| format!("the {program} command could not be found"))?;
    // A script needs its own interpreter, which an app started from the desktop
    // may not have on its PATH.
    let beside = path.parent().map(Path::to_path_buf);
    let dirs = home.path.iter().chain(&beside).chain(&home.program_dirs);
    let dirs = std::env::join_paths(dirs).map_err(|_| "the command PATH could not be used".to_owned())?;
    let mut command = std::process::Command::new(path);
    if program == "claude" {
        if let Some(dir) = &home.claude_config_dir {
            command.env("CLAUDE_CONFIG_DIR", dir);
        } else {
            command.env_remove("CLAUDE_CONFIG_DIR");
        }
    }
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
    let mut child = command
        .args(args)
        .env("HOME", &home.root)
        .env("USERPROFILE", &home.root)
        .env("CODEX_HOME", home.codex())
        .env("PATH", dirs)
        .stdin(if input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| because(&format!("{program} could not be started"), None, &error))?;
    // Do not let a client that never reads stall the deadline.
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        let input = input.to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }
    finish_program(child, program, args, deadline).map_err(Failure::from)
}

/// Kill and reap a client that hangs, so later changes can proceed.
fn finish_program(
    mut child: std::process::Child,
    program: &str,
    args: &[&str],
    deadline: Instant,
) -> Result<(), String> {
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} could not be waited for"));
            }
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{program} did not finish in time"));
        }
        std::thread::sleep(remaining.min(Duration::from_millis(10)));
    };
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` did not succeed", args.join(" ")))
    }
}

/// Put `entry` under `key` as `ibis`, or take `ibis` out when it is `None`,
/// leaving every other byte as it is.
fn edit_json(
    home: &Home,
    path: &Path,
    key: &str,
    expected: Option<&Value>,
    entry: Option<String>,
) -> Result<(), String> {
    edit_file(home, path, |text| json_edited(text, key, expected, entry.as_deref()))
}

mod jsonc;

/// Put setup's `[mcp_servers.ibis]` table naming `command`, or take it out
/// when it is `None`, keeping every other line, comment and table.
fn edit_toml(
    home: &Home,
    path: &Path,
    expected: Option<&Value>,
    command: Option<(&str, &[&str])>,
) -> Result<(), String> {
    edit_file(home, path, |text| {
        if toml_servers(text)?.get(COMMAND) != expected {
            return Err(CHANGED.to_owned());
        }
        let mut document: toml_edit::DocumentMut =
            text.parse().map_err(|_| "its config.toml can't be read".to_owned())?;
        let servers = document.entry("mcp_servers").or_insert_with(|| {
            let mut table = toml_edit::Table::new();
            table.set_implicit(true);
            toml_edit::Item::Table(table)
        });
        let values = |args: &[&str]| args.iter().copied().collect::<toml_edit::Array>();
        // `mcp_servers = { ... }` is as valid as `[mcp_servers]`; keep its form.
        match (servers, command) {
            (toml_edit::Item::Table(servers), Some((command, args))) => {
                let mut table = toml_edit::Table::new();
                table.insert("command", toml_edit::value(command));
                table.insert("args", toml_edit::value(values(args)));
                servers.insert(COMMAND, toml_edit::Item::Table(table));
            }
            (toml_edit::Item::Value(toml_edit::Value::InlineTable(servers)), Some((command, args))) => {
                let mut table = toml_edit::InlineTable::new();
                table.insert("command", command.into());
                table.insert("args", toml_edit::Value::Array(values(args)));
                servers.insert(COMMAND, toml_edit::Value::InlineTable(table));
            }
            (servers, None) if servers.is_table_like() => {
                if let Some(servers) = servers.as_table_like_mut() {
                    servers.remove(COMMAND);
                }
            }
            _ => return Err("its mcp_servers setting is not a table".to_owned()),
        }
        let written = document.to_string();
        // A file with Windows line endings throughout keeps them throughout.
        let crlf = text.contains("\r\n") && !text.replace("\r\n", "").contains('\n');
        Ok(if crlf {
            written.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            written
        })
    })
}

/// A JSON object's fields as they are written.
type Fields = IndexMap<String, Box<RawValue>>;

/// A settings file's own fields, and the servers it holds under `key`. A name
/// that is there twice is refused, since saving would lose one of the two.
fn json_settings(text: &str, key: &str) -> Result<(Fields, Fields), String> {
    const PLAIN: &str = "its settings file is not plain JSON (it may hold comments)";
    if text.trim().is_empty() {
        return Ok((Fields::new(), Fields::new()));
    }
    let top = json_fields(text, || PLAIN.to_owned())?;
    let servers = match top.get(key) {
        Some(raw) => json_fields(raw.get(), || format!("its \"{key}\" setting is not an object"))?,
        None => Fields::new(),
    };
    Ok((top, servers))
}

fn json_fields(text: &str, unreadable: impl FnOnce() -> String) -> Result<Fields, String> {
    /// Every field in order, a repeated name included.
    struct Written(Vec<(String, Box<RawValue>)>);
    impl<'de> serde::Deserialize<'de> for Written {
        fn deserialize<D: serde::Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
            struct Visit;
            impl<'de> serde::de::Visitor<'de> for Visit {
                type Value = Written;
                fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    out.write_str("an object")
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Written, A::Error> {
                    let mut fields = Vec::new();
                    while let Some(field) = map.next_entry()? {
                        fields.push(field);
                    }
                    Ok(Written(fields))
                }
            }
            input.deserialize_map(Visit)
        }
    }
    let Written(written) = serde_json::from_str(text).map_err(|_| unreadable())?;
    let mut fields = Fields::new();
    for (name, value) in written {
        if fields.contains_key(&name) {
            return Err(format!(
                "its settings file has \"{name}\" twice, so Ibis leaves it alone"
            ));
        }
        fields.insert(name, value);
    }
    Ok(fields)
}

/// The JSON file's text with `entry` under `key` as `ibis`, or without it.
/// No other byte changes.
fn json_edited(text: &str, key: &str, expected: Option<&Value>, entry: Option<&str>) -> Result<String, String> {
    // Only Zed's file may hold comments, and a name that is there twice is refused.
    if key != "context_servers" {
        json_settings(text, key)?;
    }
    jsonc::edited(text, key, expected, entry)
}

/// Write the file `edit` makes of its text: staged beside it, with a private
/// backup of what was there, and only if nothing changed it meanwhile.
fn edit_file(home: &Home, path: &Path, edit: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| because("its settings folder could not be created", None, &error))?;
    }
    // Serialize Ibis writers of this file, including separate CLI and daemon processes.
    let lock_error = "its settings file could not be locked";
    let locked = |error: std::io::Error| because(lock_error, None, &error);
    let locks = home.locks.as_ref().ok_or(lock_error)?;
    fs::create_dir_all(locks).map_err(locked)?;
    let target = fs::canonicalize(path.parent().ok_or(lock_error)?)
        .map_err(locked)?
        .join(path.file_name().ok_or(lock_error)?);
    let key = Fingerprint::of_bytes(target.as_os_str().as_encoded_bytes());
    let lock = ibis_os::atomic_file::open_private(&locks.join(key.as_str())).map_err(locked)?;
    // Another Ibis window or command is changing this file.
    let _lock = ibis_os::atomic_file::FileLock::acquire(lock, Duration::from_millis(500)).map_err(locked)?;
    let before = read_file(path)?;
    let text = before.as_deref().unwrap_or_default();
    let written = edit(text)?;
    let unwritten = |error: std::io::Error| because("the file could not be written", Some(path), &error);
    let staged = ibis_os::atomic_file::AtomicFile::new(path, written.as_bytes())
        .and_then(ibis_os::atomic_file::AtomicFile::stored)
        .map_err(unwritten)?;
    let backup = if before.is_some() {
        let unsaved = |error: std::io::Error| {
            format!(
                "{}; nothing was changed",
                because("a backup of the file could not be written", None, &error)
            )
        };
        let (backup, mut file) = ibis_os::atomic_file::create_numbered(path, ".ibis-backup").map_err(unsaved)?;
        file.write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
            .inspect_err(|_| {
                let _ = fs::remove_file(&backup);
            })
            .map_err(unsaved)?;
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
            Err(CHANGED.to_owned())
        }
    });
    if let Err(reason) = checked {
        if let Some(backup) = backup {
            fs::remove_file(backup).map_err(|_| format!("{reason}; its new backup could not be removed"))?;
        }
        return Err(reason);
    }
    let written = if before.is_some() {
        staged.replace()
    } else {
        staged.create()
    };
    // A backup is kept only beside a change that was made.
    written.map_err(|error| {
        if let Some(backup) = backup {
            let _ = fs::remove_file(backup);
        }
        unwritten(error)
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
