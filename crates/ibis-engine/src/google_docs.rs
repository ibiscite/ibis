//! A Google Docs grant belongs to this running app. Only a native answer
//! to the current notice can issue one. Closing Ibis revokes it.
use crate::catalogue;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

#[cfg(test)]
#[test]
fn setup_only_prompts_for_a_supported_pinned_origin() {
    for origin in ["null", "https://-bad.googleusercontent.com", "https://ibiscite.org/"] {
        assert!(pairing_notice(origin).is_none());
    }
}

#[derive(Serialize, serde::Deserialize)]
pub struct PairingNotice {
    pub id: String,
    pub title: String,
    pub origin: String,
    pub allow: String,
    pub cancel: String,
}

fn pairing_notice(origin: &str) -> Option<PairingNotice> {
    if !deployment(origin) {
        return None;
    }
    let say = |key| catalogue::say(catalogue::language(), key, &[]);
    Some(PairingNotice {
        id: random_key()?,
        title: say("google-docs-pair"),
        origin: origin.to_owned(),
        allow: say("google-docs-allow"),
        cancel: say("settings-cancel"),
    })
}

fn random_key() -> Option<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).ok()?;
    use std::fmt::Write;
    let mut key = String::with_capacity(64);
    for byte in bytes {
        write!(key, "{byte:02x}").ok()?;
    }
    Some(key)
}

// A deployment pins exactly one origin. This checks configuration only.
// Never match a request by suffix or reflect a supplied origin.
pub fn deployment(value: &str) -> bool {
    value == "https://ibiscite.org"
        || value
            .strip_prefix("https://")
            .and_then(|s| s.strip_suffix(".googleusercontent.com"))
            .is_some_and(|host| {
                !host.is_empty()
                    && !host.starts_with('-')
                    && !host.ends_with('-')
                    && host.len() <= 63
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
}

#[derive(Default)]
pub struct Pairing {
    pending: Mutex<Option<(String, mpsc::Sender<bool>)>>,
    token: Mutex<Option<String>>,
}

impl Pairing {
    pub fn answer(&self, answer: Answer) {
        if let Ok(pending) = self.pending.lock()
            && let Some((id, reply)) = pending.as_ref()
            && answer.id == *id
        {
            let _ = reply.send(answer.allow);
        }
    }

    pub fn pair(
        &self,
        origin: &str,
        show: impl FnOnce(&PairingNotice) -> bool,
        revoke: impl FnOnce(),
    ) -> Result<String, ConsentError> {
        use ConsentError::*;
        let notice = pairing_notice(origin).ok_or(Denied)?;
        let (tx, rx) = mpsc::channel();
        {
            let mut pending = self.pending.lock().map_err(|_| Denied)?;
            if pending.is_some() {
                return Err(Pending);
            }
            *pending = Some((notice.id.clone(), tx));
        }
        let allowed = show(&notice) && rx.recv_timeout(Duration::from_secs(60)) == Ok(true);
        let mut pending = self.pending.lock().map_err(|_| Denied)?;
        *pending = None;
        let token = allowed.then(random_key).flatten();
        let mut saved = self.token.lock().map_err(|_| Denied)?;
        *saved = None;
        revoke();
        *saved = token.clone();
        token.ok_or(Denied)
    }

    /// Only the current grant can disconnect its own sessions.
    pub fn disconnect(&self, header: Option<&[u8]>, revoke: impl FnOnce()) -> bool {
        self.token.lock().is_ok_and(|mut saved| {
            if saved
                .take_if(|token| header == Some(format!("Bearer {token}").as_bytes()))
                .is_none()
            {
                return false;
            }
            revoke();
            true
        })
    }

    pub fn accepts(&self, header: Option<&[u8]>) -> bool {
        self.token.lock().is_ok_and(|saved| {
            saved
                .as_ref()
                .is_some_and(|token| header == Some(format!("Bearer {token}").as_bytes()))
        })
    }
}

#[cfg(test)]
#[test]
fn only_the_current_native_answer_grants_access_and_denial_revokes_it() {
    let pairing = Pairing::default();
    let origin = "https://invented.googleusercontent.com";
    let grant = |allow| {
        pairing.pair(
            origin,
            |notice| {
                assert!(matches!(
                    pairing.pair(origin, |_| panic!(), || panic!()),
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
            || {},
        )
    };
    let token = grant(true).unwrap();
    let header = format!("Bearer {token}");
    assert!(pairing.accepts(Some(header.as_bytes())));
    assert!(grant(false).is_err());
    assert!(!pairing.accepts(Some(header.as_bytes())));
    assert!(serde_json::from_str::<Answer>(r#"{"id":"a","allow":true,"extra":1}"#).is_err());
}
