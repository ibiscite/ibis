//! A Google Docs grant belongs to this running app. Only a native answer
//! to the current notice can issue one. Closing Ibis revokes it.
use crate::catalogue;
use serde::Serialize;

#[derive(Serialize, serde::Deserialize)]
pub struct PairingNotice {
    pub id: String,
    pub title: String,
    pub origin: String,
    pub allow: String,
    pub cancel: String,
}

pub fn pairing_notice(origin: &str) -> Option<PairingNotice> {
    let say = |key| catalogue::say(catalogue::language(), key, &[]);
    Some(PairingNotice {
        id: random_key()?,
        title: say("google-docs-pair"),
        origin: origin.to_owned(),
        allow: say("google-docs-allow"),
        cancel: say("settings-cancel"),
    })
}

pub fn random_key() -> Option<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).ok()?;
    use std::fmt::Write;
    let mut key = String::with_capacity(64);
    for byte in bytes {
        write!(key, "{byte:02x}").ok()?;
    }
    Some(key)
}
