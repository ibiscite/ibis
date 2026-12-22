use super::*;

/// What setup has done on this computer.
#[derive(serde::Serialize, serde::Deserialize, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WordStatus {
    /// Desktop Word is on this computer.
    pub word: bool,
    /// The certificate and key exist and load.
    pub certificate: bool,
    /// This account trusts the certificate.
    pub trusted: bool,
    /// Word lists the add-in.
    pub add_in: bool,
    /// Something answers on the pane's port.
    pub serving: bool,
    /// What answers on the port is not Ibis.
    pub port_busy: bool,
    /// The certificate has ended or soon will: setup makes a new one.
    pub renew: bool,
    /// Word lists an older add-in than this Ibis serves.
    pub outdated: bool,
    /// Word lists the add-in, but this command cannot read Word's copy (on
    /// a Mac, privacy protection can allow a look but not a read), so it
    /// cannot tell whether it is current.
    pub unreadable: bool,
}

impl WordStatus {
    /// A registry key may survive an uninstall. Check the actual executable
    /// in both registry views, without launching Word.
    #[cfg(windows)]
    pub fn windows_host() -> bool {
        use winsafe::{HKEY, RegistryValue, co::RRF};
        let key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\Winword.exe";
        [RRF::SUBKEY_WOW6464KEY, RRF::SUBKEY_WOW6432KEY]
            .into_iter()
            .any(|view| {
                let Ok(RegistryValue::Sz(exe)) =
                    HKEY::LOCAL_MACHINE.RegGetValue(Some(key), None, RRF::RT_REG_SZ | view)
                else {
                    return false;
                };
                let path = Path::new(exe.trim_matches('"'));
                path.is_absolute() && path.is_file()
            })
    }

    #[cfg(windows)]
    pub fn windows_manifest(key: &str, name: &str) -> Option<PathBuf> {
        use winsafe::{HKEY, RegistryValue, co::RRF};
        let RegistryValue::Sz(path) = HKEY::CURRENT_USER
            .RegGetValue(Some(key), Some(name), RRF::RT_REG_SZ)
            .ok()?
        else {
            return None;
        };
        Some(PathBuf::from(path))
    }

    /// Repair concerns installed files and trust. A stopped server only needs a restart.
    pub fn configured(self) -> bool {
        self.certificate && self.trusted && self.add_in && !self.renew && !self.outdated && !self.unreadable
    }

    pub fn ready(self) -> bool {
        self.state() == WordState::Ready
    }

    pub fn state(self) -> WordState {
        match self {
            Self { word: false, .. } => WordState::NoWord,
            Self { renew: true, .. } => WordState::Expired,
            _ if self.outdated || self.unreadable => WordState::Outdated,
            _ if !self.configured() => WordState::Needed,
            _ if self.port_busy => WordState::PortBusy,
            _ if !self.serving => WordState::Stopped,
            _ => WordState::Ready,
        }
    }
}

/// The platform helper reports its observations once, for the terminal and the RPC.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct WordReport {
    #[serde(flatten)]
    pub details: WordStatus,
    pub state: WordState,
    pub ready: bool,
    #[serde(flatten)]
    pub copies: Option<WordCopies>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum WordState {
    PortBusy,
    Stopped,
    Ready,
    NoWord,
    Expired,
    Outdated,
    Needed,
}

/// The bundled command owns the platform-specific certificate and add-in
/// installation. Never expose its terminal diagnostics to the app.
pub(super) struct Module;

impl Destination for Module {
    fn id(&self) -> &'static str {
        ID
    }

    fn row(&self) -> Row {
        integration_row(
            WritingApp::Word,
            RowId::WordPane,
            "settings-word",
            "settings-word-line",
            "settings-word-help",
            &["settings-word-words"],
        )
    }

    fn setup(&self, request: IntegrationRequest, _: &Owner) -> Result<IntegrationResult, EngineError> {
        use IntegrationAction::*;
        if !cfg!(any(target_os = "macos", windows)) {
            return Err(ErrorCode::Usage.into());
        }
        let program = std::env::current_exe().map_err(|_| EngineError::new(ErrorCode::Internal))?;
        let run = |verb: &str| {
            let mut command = std::process::Command::new(&program);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0800_0000);
            }
            let output = command
                .args(["--json", "word", verb])
                .stdin(std::process::Stdio::null())
                .output()
                .ok()?;
            output.status.success().then_some(output.stdout)
        };
        let language = request.language;
        let read = || {
            let bytes = run("status")?;
            let WordReport {
                mut details, copies, ..
            } = serde_json::from_slice(&bytes).ok()?;
            details.serving |= request.server_ready == Some(true);
            if copies.is_some() && request.placement_blocked == Some(false) {
                details.unreadable = false;
            }
            let state = details.state();
            let mut result = word_row(
                language,
                state,
                copies.is_some() && request.placement_blocked == Some(true),
            );
            result.copies = copies;
            Some(result)
        };
        let failed = || crate::catalogue::say(language, "picker-native-request-failed", &[]);
        let retry = || IntegrationResult {
            status: failed(),
            button: Some(button(language, "settings-word-try-again", WordStatus {})),
            ..Default::default()
        };
        let Some(current) = read() else { return Ok(retry()) };
        let verb = match request.action {
            SetUpWord {} => "setup",
            RemoveWord {} => "remove",
            _ => return Ok(current),
        };
        if !current.button.is_some_and(|b| b.action == request.action) {
            return Err(ErrorCode::BadInput.into());
        }
        let success = run(verb).is_some();
        let mut result = read().unwrap_or_else(retry);
        if success && matches!(request.action, RemoveWord {}) {
            result.word_server = Some(WordServerChange::Stop);
        } else if !success {
            result.problem = Some(failed());
        }
        Ok(result)
    }
}

fn word_row(language: Language, state: WordState, blocked: bool) -> IntegrationResult {
    use IntegrationAction::*;
    use WordEffect::*;
    use WordState::*;
    let (status, due) = match state {
        Ready | Outdated | Stopped | PortBusy if blocked => (
            "refresh-blocked",
            Some(("show-files", WordStatus {}, Some(RevealFiles))),
        ),
        Ready => ("ready", Some(("remove", RemoveWord {}, None))),
        NoWord => ("missing", None),
        Needed => ("needed", Some(("set-up", SetUpWord {}, Some(StopServer)))),
        Expired => ("expired", Some(("renew", SetUpWord {}, Some(StopServer)))),
        Outdated => ("outdated", Some(("update", SetUpWord {}, Some(StopServer)))),
        Stopped => ("stopped", Some(("restart", WordStatus {}, Some(RestartServer)))),
        PortBusy => ("port-busy", Some(("try-again", WordStatus {}, Some(RestartServer)))),
    };
    let text = |id: &str| crate::catalogue::say(language, &format!("settings-word-{id}"), &[]);
    IntegrationResult {
        status: text(status),
        button: due.map(|(label, action, before)| IntegrationButton {
            label: text(label),
            before,
            open: None,
            progress: match action {
                SetUpWord {} => Some(text("working")),
                RemoveWord {} => Some(text("removing")),
                _ => None,
            },
            action,
        }),
        word_server: (!blocked && state == Stopped).then_some(WordServerChange::Start),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_readiness_requires_a_host_current_manifest_and_live_server() {
        let ready = WordStatus {
            word: true,
            certificate: true,
            trusted: true,
            add_in: true,
            serving: true,
            ..Default::default()
        };
        for (facts, state) in [
            (ready, WordState::Ready),
            (WordStatus { word: false, ..ready }, WordState::NoWord),
            (
                WordStatus {
                    unreadable: true,
                    ..ready
                },
                WordState::Outdated,
            ),
            (
                WordStatus {
                    serving: false,
                    ..ready
                },
                WordState::Stopped,
            ),
            (
                WordStatus {
                    port_busy: true,
                    ..ready
                },
                WordState::PortBusy,
            ),
        ] {
            assert_eq!(facts.state(), state);
            assert_eq!(facts.ready(), state == WordState::Ready);
        }
    }

    #[test]
    fn word_recovery_never_prompts_for_trust_to_restart_or_reveal() {
        use IntegrationAction::*;
        use WordEffect::*;
        use WordState::*;
        for language in Language::ALL {
            let row = |state, blocked| word_row(language, state, blocked);
            for state in [Stopped, PortBusy] {
                let button = row(state, false).button.unwrap();
                assert_eq!(button.before, Some(RestartServer));
                assert_eq!(button.action, WordStatus {});
                assert!(button.progress.is_none());
            }
            assert!(row(NoWord, false).button.is_none());
            for state in [Ready, Outdated] {
                let shown = row(state, true);
                assert_eq!(shown.button.unwrap().before, Some(RevealFiles));
                assert!(!shown.status.starts_with("settings-"));
            }
            for state in [Expired, Outdated, Needed] {
                let button = row(state, false).button.unwrap();
                assert_eq!(button.action, SetUpWord {});
                assert!(button.progress.is_some());
            }
            assert_eq!(row(Ready, false).button.unwrap().action, RemoveWord {});
        }
    }
}
