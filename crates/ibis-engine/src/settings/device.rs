//! Local settings never enter a portable backup. Every external value goes
//! through the same typed request as its row, including access revocation.
use super::{Device, Owner, native};
use Write::*;
use ibis_core::contract::settings::{
    OnlineService, SettingsChangeRequest as Change, SettingsEntry, SettingsRowId as Row,
};
use ibis_core::contract::{EngineError, ErrorCode};
use serde_json::{Value, json};

pub(super) enum Write {
    Switch(fn(bool) -> Change),
    Request(fn(Value) -> Result<Change, EngineError>),
    Catalogue(fn(&Owner, Value) -> Result<(), EngineError>),
}

type Kept = fn(&mut Device) -> &mut dyn native::Kept;

pub(super) struct Setting {
    pub key: &'static str,
    pub label: &'static str,
    pub read: fn(&Device) -> Value,
    pub change: Write,
    // Only rows that can safely be cleared with their page.
    reset: Option<(Row, Kept)>,
}

impl Setting {
    pub fn toggle(&self, on: bool) -> Change {
        let Switch(make) = self.change else { unreachable!() };
        make(on)
    }
}

pub(super) fn replace_lab(settings: &mut super::Settings, lab: Option<crate::online::catalogue_search::LabCatalogue>) {
    if settings.device.lab_catalogue != lab {
        settings.portable.edit_online_services().remove(&OnlineService::Lab);
        settings.device.lab_catalogue = lab;
    }
}

fn bad() -> EngineError {
    ErrorCode::BadInput.into()
}
fn optional(value: Value) -> Result<Option<String>, EngineError> {
    serde_json::from_value(value).map_err(|_| bad())
}
pub(super) fn flag(value: Value) -> Result<bool, EngineError> {
    value.as_bool().ok_or_else(bad)
}

macro_rules! switches {
    (read $value:expr, plain, $default:expr) => { $value };
    (read $value:expr, optional, $default:expr) => { $value.unwrap_or($default) };
    (write $value:expr, plain, $default:expr) => { $value };
    (write $value:expr, optional, $default:expr) => { ($value != $default).then_some($value) };
    ($($name:ident $key:ident: $storage:ident($default:literal), $label:literal, $request:ident($arg:ident), $access:literal;)*) => {
        $(pub(super) const $name: Setting = Setting {
            key: stringify!($key),
            label: $label,
            read: |device| json!(switches!(read device.$key, $storage, $default)),
            change: Switch(|on| Change::$request { $arg: on }),
            reset: None,
        };)*
        pub(super) fn set(device: &mut Device, request: &Change) {
            match request {
                $(Change::$request { $arg } => {
                    if $access { device.edit_ai_access(); }
                    device.$key = switches!(write *$arg, $storage, $default);
                })*
                _ => unreachable!("only declared switches"),
            }
        }
        const SWITCHES: &[Setting] = &[$($name,)*];
    }
}

switches! {
    PAUSE pause_ai: plain(false), "settings-pause-ai", PauseAi(paused), true;
    QUERY_LOG ai_log_queries: plain(false), "ai-apps-log-queries", SetAiQueryLog(enabled), false;
    OUTSIDE attachment_text_outside_library: plain(false), "attachment-text-outside-label", SetOutsideFiles(enabled), true;
    BETTER zotero_better_bibtex: optional(true), "settings-zotero-better-bibtex", SetZoteroBetterBibtex(enabled), false;
}

const FIELDS: &[Setting] = &[
    Setting {
        key: "editor_endpoint",
        reset: Some((Row::EditorEndpoint, |d| &mut d.editor_endpoint)),
        label: "settings-editor-title",
        read: |d| json!(d.editor_endpoint.is_some()),
        change: Request(|v| Ok(Change::SetEditorEndpoint { on: flag(v)? })),
    },
    Setting {
        key: "zotero_profile",
        reset: Some((Row::ZoteroProfile, |d| &mut d.zotero_profile)),
        label: "settings-zotero-profile",
        read: |d| json!(d.zotero_profile),
        change: Request(|v| Ok(Change::SetZoteroProfile { profile: optional(v)? })),
    },
    Setting {
        key: "university_domain",
        reset: None,
        label: "university-domain",
        read: |d| json!(d.university_domain),
        change: Request(|v| {
            let text = optional(v)?;
            if text.as_deref().is_some_and(|s| s.trim().is_empty()) {
                return Err(bad());
            }
            Ok(Change::Enter {
                entry: SettingsEntry::UniversityDomain {},
                text,
            })
        }),
    },
    Setting {
        key: "university_library",
        reset: None,
        label: "university-title",
        read: |d| {
            let library = crate::online::university::Library::offered(d);
            json!({"off":d.university_library.as_deref()==Some("off"),
            "suggestion":library.as_ref().map(|l|l.label()),
            "confirmed":library.as_ref().is_some_and(|l|l.confirmed(d)),
            "confirm":library.map(|l|l.token)})
        },
        change: Request(|v| Ok(Change::SetUniversityLibrary { decision: optional(v)? })),
    },
    Setting {
        key: "backup_folder",
        reset: None,
        label: "settings-backup-folder",
        read: |d| json!(d.backup_folder),
        change: Request(|v| {
            Ok(Change::Enter {
                entry: SettingsEntry::BackupFolder {},
                text: optional(v)?,
            })
        }),
    },
    Setting {
        key: "lab_catalogue",
        label: "settings-online-service-lab",
        reset: None,
        read: |d| json!(d.lab_catalogue),
        change: Catalogue(|owner, value| {
            let lab: Option<crate::online::catalogue_search::LabCatalogue> =
                serde_json::from_value(value).map_err(|_| bad())?;
            if let Some(catalogue) = &lab {
                catalogue.validate()?;
            }
            native::change_device(owner, |settings| {
                replace_lab(settings, lab);
            })
        }),
    },
    Setting {
        key: "bnf_endpoint",
        label: "settings-online-service-bnf",
        reset: None,
        read: |d| json!(d.bnf_endpoint),
        change: Catalogue(|owner, value| {
            let address = optional(value)?;
            if let Some(url) = &address {
                crate::online::catalogue_search::validate_endpoint(url, OnlineService::Bnf)?;
            }
            native::change_device(owner, |settings| {
                if settings.device.bnf_endpoint != address {
                    settings.portable.edit_online_services().remove(&OnlineService::Bnf);
                    settings.device.bnf_endpoint = address;
                }
            })
        }),
    },
];

pub(super) fn find(key: &str) -> Option<&'static Setting> {
    SWITCHES.iter().chain(FIELDS).find(|s| s.key == key)
}

pub(super) fn row(id: Row) -> Option<&'static Setting> {
    match id {
        Row::PauseAi => Some(&PAUSE),
        Row::BackupFolder => find("backup_folder"),
        _ => FIELDS.iter().find(|s| s.reset.is_some_and(|(row, _)| row == id)),
    }
}

pub(super) fn kept(device: &mut Device, id: Row) -> Option<&mut dyn native::Kept> {
    Some((row(id)?.reset?.1)(device))
}
