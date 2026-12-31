//! The Google Docs connection lasts until the person disconnects it. Only a
//! native answer to the current notice can issue one. The settings file holds
//! a hash of its random key, and a Disconnect in Settings reaches the running
//! listener at its next request. The hash keeps the key itself from a reader,
//! but not the access: a program of the person's that reads the file can make a
//! pass from it, and search the library while Ibis runs and this stands.
//!
//! Any program can listen at our port while Ibis is closed. So the sidebar never
//! sends the key: this app proves first that it knows its hash, and both derive
//! a pass from it that ends with this process.
//!
//! Google serves every script's pages from an address of its own, so nobody can
//! know the sidebar's in advance. Any script's page may ask; the notice shows
//! the number the sidebar shows, and an address keeps only its own key.
use crate::{
    catalogue,
    settings::{self, SettingsError},
};
use ibis_core::contract::Fingerprint;
use ibis_os::sync::MutexExt;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

/// Google Docs is turned on. Off, nothing listens for it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct GoogleDocs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grant: Option<Grant>,
}

impl GoogleDocs {
    pub fn connected(&self) -> bool {
        self.grant.is_some()
    }
}

/// Where the listener says how a document gets the sidebar.
pub const INSTALL: &str = "http://127.0.0.1:37478/install";

/// The one connected sidebar. It stays on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Grant {
    origin: String,
    key: Fingerprint,
}

/// What this app answers a sidebar that asks whether it is Ibis.
#[derive(Serialize)]
pub struct Greeting {
    salt: String,
    proof: Fingerprint,
}

/// A pass, and the hash of the key it came from.
type Pass = (Fingerprint, Fingerprint);
/// The oldest pass goes; its sidebar asks for another by itself.
const MOST_PASSES: usize = 64;

#[cfg(test)]
#[test]
fn setup_only_prompts_for_a_page_of_a_google_script_with_its_number() {
    let origin = "https://n-invented-0lu-script.googleusercontent.com";
    assert!(pairing_notice(origin, "4821").is_some_and(|notice| notice.detail.contains("4821")));
    for code in ["", "482", "48211", "48 1", "allow"] {
        assert!(pairing_notice(origin, code).is_none(), "{code}");
    }
    for origin in [
        "null",
        "https://ibiscite.org",
        "https://-script.googleusercontent.com",
        "https://script.googleusercontent.com",
        "https://lh3.googleusercontent.com",
        "https://a.b-script.googleusercontent.com",
        "https://-bad-script.googleusercontent.com",
        "http://n-invented-script.googleusercontent.com",
        "https://n-invented-script.googleusercontent.com/",
        "https://n-invented-script.googleusercontent.com.example",
    ] {
        assert!(pairing_notice(origin, "4821").is_none(), "{origin}");
    }
}

#[derive(Serialize, serde::Deserialize)]
pub struct PairingNotice {
    pub id: String,
    pub title: String,
    /// What to compare before allowing it.
    pub detail: String,
    pub allow: String,
    pub cancel: String,
}

fn pairing_notice(origin: &str, code: &str) -> Option<PairingNotice> {
    if !sidebar(origin) || code.len() != 4 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let say = |key| catalogue::say(catalogue::language(), key, &[]);
    Some(PairingNotice {
        id: random_key()?,
        title: say("google-docs-pair"),
        detail: catalogue::say(catalogue::language(), "google-docs-pair-detail", &[("code", code)]),
        allow: say("google-docs-allow"),
        cancel: say("settings-cancel"),
    })
}

fn random_key() -> Option<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(ibis_core::contract::hex(&bytes))
}

/// Whether Google serves a script's page from this address. It says nothing
/// about whose script it is: that takes the person's answer.
pub fn sidebar(origin: &str) -> bool {
    origin
        .strip_prefix("https://")
        .and_then(|rest| rest.strip_suffix("-script.googleusercontent.com"))
        .is_some_and(|host| {
            !host.is_empty()
                && !host.starts_with('-')
                && host.len() <= 56
                && host
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub id: String,
    pub allow: bool,
}

#[derive(Debug)]
pub enum ConsentError {
    Pending,
    Denied,
    /// Allowed, but this computer could not keep the connection.
    Unsaved,
}

pub struct Pairing {
    settings: PathBuf,
    pending: Mutex<Option<(String, mpsc::Sender<bool>)>>,
    /// Refusals in a row, and the last one's time.
    refused: Mutex<(u8, Option<Instant>)>,
    passes: Mutex<VecDeque<Pass>>,
}

/// After this many refusals in a row, a page can't ask again for a while.
const MOST_REFUSED: u8 = 3;
const QUIET: Duration = Duration::from_secs(60);
/// How many works a notice names. The rest are counted.
const NAMED: usize = 5;

impl Pairing {
    pub fn new(settings: PathBuf) -> Self {
        Self {
            settings,
            pending: Mutex::default(),
            refused: Mutex::default(),
            passes: Mutex::default(),
        }
    }

    /// Proves to the connected sidebar that this is Ibis, and lets it in.
    /// Nothing for any other address.
    pub fn greet(&self, origin: &str, nonce: &str) -> Result<Option<Greeting>, SettingsError> {
        let Some(Grant { key, .. }) = self.grant()?.filter(|grant| grant.origin == origin) else {
            return Ok(None);
        };
        let Some(salt) = random_key().filter(|salt| nonce.len() == salt.len()) else {
            return Ok(None);
        };
        // Both sides hold the key's hash. Neither value leads back to it.
        let made = |role| Fingerprint::of_bytes(format!("ibis {role} {nonce}{salt}{}", key.as_str()).as_bytes());
        let (proof, pass) = (made("app"), made("sidebar"));
        let mut passes = self.passes.recover_lock();
        passes.truncate(MOST_PASSES - 1);
        passes.push_front((pass, key));
        Ok(Some(Greeting { salt, proof }))
    }

    fn grant(&self) -> Result<Option<Grant>, SettingsError> {
        let loaded = settings::load(&self.settings);
        match loaded.problem {
            Some(problem) => Err(problem),
            None => Ok(loaded.settings.device.google_docs.and_then(|docs| docs.grant)),
        }
    }

    /// The connection a request's pass came from, while it stands.
    fn passed(&self, origin: &str, header: Option<&[u8]>) -> impl Fn(&Grant) -> bool {
        let key = header
            .and_then(|header| header.strip_prefix(b"Bearer "))
            .and_then(|pass| {
                let passes = self.passes.recover_lock();
                let (_, key) = passes.iter().find(|(known, _)| known.as_str().as_bytes() == pass)?;
                Some(key.clone())
            });
        move |grant| grant.origin == origin && Some(&grant.key) == key.as_ref()
    }

    pub fn answer(&self, answer: Answer) {
        if let Ok(pending) = self.pending.lock()
            && let Some((id, reply)) = pending.as_ref()
            && answer.id == *id
        {
            let _ = reply.send(answer.allow);
        }
    }

    /// One notice at a time, and none for a while after several refusals.
    fn ask(&self, notice: &PairingNotice, show: impl FnOnce(&PairingNotice) -> bool) -> Result<bool, ConsentError> {
        use ConsentError::*;
        if let Ok(refused) = self.refused.lock()
            && refused.0 >= MOST_REFUSED
            && refused.1.is_some_and(|last| last.elapsed() < QUIET)
        {
            return Err(Pending);
        }
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = self.pending.lock().map_err(|_| Denied)?;
            if pending.is_some() {
                return Err(Pending);
            }
            *pending = Some((notice.id.clone(), tx));
        }
        let allowed = show(notice) && rx.recv_timeout(Duration::from_secs(60)) == Ok(true);
        let mut pending = self.pending.lock().map_err(|_| Denied)?;
        *pending = None;
        if let Ok(mut refused) = self.refused.lock() {
            *refused = if allowed {
                (0, None)
            } else {
                (refused.0.saturating_add(1), Some(Instant::now()))
            };
        }
        Ok(allowed)
    }

    /// The library's current details of the works with these `titles` go into
    /// the document, if the person agrees now. Without any the document still
    /// learns that they aren't there, so that takes a yes too. The request can come from a
    /// script someone changed, so no earlier yes covers it.
    pub fn update(&self, titles: &[String], show: impl FnOnce(&PairingNotice) -> bool) -> Result<(), ConsentError> {
        let language = catalogue::language();
        let say = |key| catalogue::say(language, key, &[]);
        let counted = |key, count: usize| catalogue::say(language, key, &[("count", &count.to_string())]);
        let mut detail = vec![if titles.is_empty() {
            say("google-docs-update-none")
        } else {
            counted("google-docs-update-detail", titles.len())
        }];
        detail.extend(titles.iter().take(NAMED).map(|title| {
            let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut short: String = title.chars().filter(|c| !c.is_control()).take(100).collect();
            if short.is_empty() {
                return say("picker-native-untitled");
            }
            if short.len() < title.len() {
                short.push('…');
            }
            short
        }));
        if titles.len() > NAMED {
            detail.push(counted("google-docs-update-more", titles.len() - NAMED));
        }
        let notice = PairingNotice {
            id: random_key().ok_or(ConsentError::Denied)?,
            title: say("google-docs-update"),
            detail: detail.join("\n"),
            allow: say("google-docs-allow"),
            cancel: say("settings-cancel"),
        };
        if self.ask(&notice, show)? {
            Ok(())
        } else {
            Err(ConsentError::Denied)
        }
    }

    /// An allowed request replaces the connection and ends its sessions.
    /// A denied one leaves the connection as it was.
    pub fn pair(
        &self,
        origin: &str,
        code: &str,
        show: impl FnOnce(&PairingNotice) -> bool,
        revoke: impl FnOnce(),
    ) -> Result<String, ConsentError> {
        use ConsentError::*;
        let notice = pairing_notice(origin, code).ok_or(Denied)?;
        if !self.turned_on() {
            return Err(Denied);
        }
        let allowed = self.ask(&notice, show)?;
        let key = allowed.then(random_key).flatten().ok_or(Denied)?;
        let (_, kept) = settings::transaction(&self.settings, |saved| {
            // Turned off while the notice was open: the answer comes too late.
            let Some(docs) = saved.device.google_docs.as_mut() else {
                return Ok::<_, SettingsError>(false);
            };
            docs.grant = Some(Grant {
                origin: origin.to_owned(),
                key: Fingerprint::of_bytes(key.as_bytes()),
            });
            Ok(true)
        })
        .map_err(|_| Unsaved)?;
        if !kept {
            return Err(Denied);
        }
        revoke();
        Ok(key)
    }

    /// Only the current connection can end itself.
    pub fn disconnect(
        &self,
        origin: &str,
        header: Option<&[u8]>,
        revoke: impl FnOnce(),
    ) -> Result<bool, SettingsError> {
        let passed = self.passed(origin, header);
        let (_, ended) = settings::transaction(&self.settings, |saved| {
            Ok::<_, SettingsError>(
                saved
                    .device
                    .google_docs
                    .as_mut()
                    .and_then(|docs| docs.grant.take_if(|grant| passed(grant)))
                    .is_some(),
            )
        })?;
        if ended {
            revoke();
        }
        Ok(ended)
    }

    /// Settings that cannot be read are an error, not a refusal: the sidebar
    /// forgets a refused key.
    pub fn accepts(&self, origin: &str, header: Option<&[u8]>) -> Result<bool, SettingsError> {
        Ok(self.grant()?.is_some_and(|grant| self.passed(origin, header)(&grant)))
    }

    /// Turned on and connected to nothing, Google Docs is off again once the
    /// app closes. A write that fails leaves it on for the next time.
    pub fn leave(&self) {
        let _ = settings::transaction(&self.settings, |saved| {
            saved.device.google_docs.take_if(|docs| !docs.connected());
            Ok::<_, SettingsError>(())
        });
    }

    /// Settings that cannot be read now turn nothing off.
    pub fn turned_on(&self) -> bool {
        let loaded = settings::load(&self.settings);
        loaded.problem.is_some() || loaded.settings.device.google_docs.is_some()
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Pairing {
    /// The header of a sidebar that holds this key.
    #[doc(hidden)]
    pub fn pass_for(&self, origin: &str, key: &str) -> String {
        let nonce = "0".repeat(64);
        let salt = self.greet(origin, &nonce).ok().flatten().map(|greeting| greeting.salt);
        let hash = Fingerprint::of_bytes(key.as_bytes());
        let made = format!("ibis sidebar {nonce}{}{}", salt.unwrap_or_default(), hash.as_str());
        format!("Bearer {}", Fingerprint::of_bytes(made.as_bytes()).as_str())
    }
}

#[cfg(test)]
#[test]
#[allow(clippy::unwrap_used)]
fn a_connection_outlives_the_app_until_either_side_disconnects() {
    use ibis_core::contract::system_actions::{IntegrationAction, IntegrationRequest};
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.json");
    let pairing = Pairing::new(path.clone());
    let origin = "https://n-invented-script.googleusercontent.com";
    let owner = settings::Owner::open(path.clone());
    let turn = |action| {
        crate::system_actions::integration(
            IntegrationRequest {
                language: catalogue::language(),
                action,
                server_ready: None,
                placement_blocked: None,
            },
            &owner,
        )
        .unwrap()
    };
    // Turned off, nobody is asked anything.
    assert!(!pairing.turned_on());
    assert!(matches!(
        pairing.pair(origin, "4821", |_| panic!(), || panic!()),
        Err(ConsentError::Denied)
    ));
    let off = turn(IntegrationAction::GoogleDocsStatus {});
    assert!(!off.docs_server);
    let on = turn(off.button.unwrap().action);
    assert!(on.docs_server);
    assert_eq!(on.button.unwrap().open.as_deref(), Some(INSTALL));
    assert!(pairing.turned_on());
    let grant = |allow| {
        pairing.pair(
            origin,
            "4821",
            |notice| {
                assert!(matches!(
                    pairing.pair(origin, "4821", |_| panic!(), || panic!()),
                    Err(ConsentError::Pending)
                ));
                pairing.answer(Answer {
                    id: "stale".into(),
                    allow: true,
                });
                pairing.answer(Answer {
                    id: notice.id.clone(),
                    allow,
                });
                true
            },
            || assert!(allow, "a denial ends no session"),
        )
    };
    let accepts = |origin: &str, key: &str| {
        // Each check starts from the file, as a restarted app does.
        let pairing = Pairing::new(path.clone());
        let pass = pairing.pass_for(origin, key);
        assert!(
            !pairing
                .accepts(origin, Some(format!("Bearer {key}").as_bytes()))
                .unwrap()
        );
        pairing.accepts(origin, Some(pass.as_bytes())).unwrap()
    };
    let key = grant(true).unwrap();
    assert!(accepts(origin, &key));
    assert!(!accepts("https://n-other-script.googleusercontent.com", &key));
    assert!(!std::fs::read_to_string(&path).unwrap().contains(&key));
    assert!(grant(false).is_err());
    assert!(accepts(origin, &key));

    let replaced = grant(true).unwrap();
    assert!(!accepts(origin, &key));

    // Settings ends the connection of a listener that is still running.
    let button = turn(IntegrationAction::GoogleDocsStatus {}).button.unwrap();
    assert_eq!(button.action, IntegrationAction::DisconnectGoogleDocs {});
    assert!(button.open.is_none());
    assert!(!turn(button.action).docs_server);
    assert!(!accepts(origin, &replaced));
    assert!(grant(true).is_err(), "off again");
    turn(IntegrationAction::TurnOnGoogleDocs {});

    let replaced = grant(true).unwrap();
    let end = |key: &str| {
        let pass = pairing.pass_for(origin, key);
        pairing.disconnect(origin, Some(pass.as_bytes()), || {}).unwrap()
    };
    assert!(!end(&key));
    assert!(accepts(origin, &replaced));
    assert!(end(&replaced));
    assert!(!accepts(origin, &replaced));

    // The sidebar's own Disconnect leaves Google Docs on, so it can ask again.
    assert!(pairing.turned_on());
    pairing.leave();
    assert!(!pairing.turned_on(), "until the app closes");
    turn(IntegrationAction::TurnOnGoogleDocs {});

    for _ in 0..MOST_REFUSED {
        assert!(matches!(grant(false), Err(ConsentError::Denied)));
    }
    assert!(matches!(
        pairing.pair(origin, "4821", |_| panic!("asked again"), || {}),
        Err(ConsentError::Pending)
    ));
    drop(owner);
    let pairing = Pairing::new(path.clone());

    std::fs::write(&path, "{").unwrap();
    assert!(pairing.accepts(origin, None).is_err());
    assert!(serde_json::from_str::<Answer>(r#"{"id":"a","allow":true,"extra":1}"#).is_err());
}
