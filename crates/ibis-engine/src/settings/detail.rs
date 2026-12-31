//! A projection of live Settings into the same small set of controls for every shell.

use super::native::{format_options, key_format, settings_catalogue, settings_catalogue_with};
use crate::service::accounts;
use ibis_core::contract::settings::{
    SettingsChangeRequest as Change, SettingsDetailAction as Effect, SettingsDetailControl as Control,
    SettingsDetailTarget as Target, *,
};
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_core::destination::{AppId, AppPaste};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsDetailResult {
    pub title: String,
    pub search_prompt: Option<String>,
    pub groups: Vec<SettingsDetailGroup>,
    pub brand_mark: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsDetailGroup {
    pub title: Option<String>,
    pub rows: Vec<SettingsDetailRow>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsDetailRow {
    pub id: String,
    pub label: String,
    pub help: Option<String>,
    pub value: Option<String>,
    pub settings_key: Option<String>,
    pub timestamp: Option<u64>,
    pub controls: Vec<Control>,
}

use self::{SettingsDetailGroup as Group, SettingsDetailResult as Page, SettingsDetailRow as Row};
use ibis_sources::zotero_source::discovery::BetterBibtex;
use std::path::Path;

pub(crate) fn read(
    request: SettingsDetailRequest,
    saved: &SettingsResult,
    recent_formats: &[String],
    engine: &crate::Engine,
    assistants: impl FnOnce() -> Result<SettingsAiResult, EngineError>,
) -> Result<Page, EngineError> {
    let query = request.query;
    if query.as_ref().is_some_and(|query| query.len() > 4096) {
        return Err(ErrorCode::BadInput.into());
    }
    let priority = || {
        saved
            .pinned_styles
            .iter()
            .map(|format| format.id.as_str())
            .chain(recent_formats.iter().map(String::as_str))
    };
    let catalogue_filtered = matches!(
        request.target,
        Target::DefaultFormat {}
            | Target::DefaultKeyFormat {}
            | Target::CitationLocale {}
            | Target::PinnedStyles {}
            | Target::AppFormat { .. }
            | Target::ProjectFormat { .. }
    );
    let mut page = match request.target {
        Target::Library {} => library(
            saved,
            &ibis_sources::zotero_source::better_bibtex(),
            crate::write::zotero_allows,
        ),
        Target::ZoteroGroups {} => zotero_groups(saved, engine)?,
        Target::ZoteroWeb {} => zotero_web(saved, engine),
        Target::SharedBib {} => shared_bib(engine),
        Target::ZoteroProfile {} => profile_choices(
            saved.zotero_profile.as_deref(),
            settings_catalogue(SettingsCatalogueRequest::ZoteroProfiles),
        )?,
        Target::DefaultFormat {} => choices(
            "settings-default-format",
            "output",
            "settings-format-default",
            saved.default_format.as_deref(),
            settings_catalogue_with(
                SettingsCatalogueRequest::Formats { query: query.clone() },
                priority().chain(saved.default_format.as_deref()),
            )?,
            query.as_deref(),
            |format| Change::SetDefaultFormat { format },
        ),
        Target::DefaultKeyFormat {} => choices(
            "settings-default-key-format",
            "key_output",
            "settings-format-default",
            saved.default_key_format.as_deref(),
            SettingsCatalogueResult {
                options: format_options(
                    query.as_deref(),
                    priority().chain(saved.default_key_format.as_deref()),
                    key_format,
                ),
            },
            query.as_deref(),
            |format| Change::SetDefaultKeyFormat { format },
        ),
        Target::CitationLocale {} => choices(
            "settings-citation-locale",
            "citation_locale",
            "settings-citation-style-default",
            saved.citation_locale.as_deref(),
            settings_catalogue(SettingsCatalogueRequest::Locales { query: query.clone() })?,
            query.as_deref(),
            |locale| Change::SetCitationLocale { locale },
        ),
        Target::PinnedStyles {} => pinned_styles(
            saved,
            settings_catalogue_with(SettingsCatalogueRequest::Styles { query: query.clone() }, priority())?,
        ),
        Target::CustomStyles {} => custom_styles(saved),
        Target::Projects {} => projects(saved),
        Target::Project { name } => project(saved, &name)?,
        Target::ProjectFormat { name } => project_formats(saved, name, query.clone())?,
        Target::Remembered {} => remembered(saved, None)?,
        Target::RememberedApp { app } => remembered(saved, Some(app))?,
        Target::AppFormat { app } => app_formats(saved, app, query.clone())?,
        Target::Assistants {} => assistant_list(assistants()?, false, engine),
        Target::AssistantGrants {} => assistant_grants(assistants()?, engine),
        Target::Assistant { id } => assistant(assistants()?, &id, saved.preferences.online_actions)?,
        Target::Import {} => backup(true),
        Target::ImportPreflight { file } => {
            let mut choose = Row::new("file", crate::catalogue::say(None, "import-preflight-title", &[])).button(
                "import-preflight-choose",
                Effect::PickFile {
                    picker: SettingsFilePicker {
                        entry: None,
                        ..picker(
                            SettingsEntry::Style {},
                            "import-preflight-choose",
                            &["bib", "bibtex", "biblatex", "ris", "xml"],
                        )
                    },
                },
            );
            if let Some(file) = file {
                let report = engine.import_preflight(std::path::Path::new(&file), &crate::Cancellation::default())?;
                choose.value = Some(report.summary(ibis_core::contract::Language::default()));
                choose.label = report.name;
                let mut rows = vec![choose];
                rows.extend(report.rejections.iter().enumerate().map(|(index, issue)| {
                    let language = ibis_core::contract::Language::default();
                    Row::new(&format!("rejection-{index}"), issue.label(language)).help(issue.explanation(language))
                }));
                Page::new("import-preflight-title", rows)
            } else {
                Page::new(
                    "import-preflight-title",
                    vec![choose.help(crate::catalogue::say(None, "import-preflight-help", &[]))],
                )
            }
        }
        Target::Export {} => backup(false),
        Target::KeptBib {} => kept_bib(saved),
        Target::BackupFolder {} => backup_folder(saved),
        Target::InstallCli {} => install_page()?,
        Target::ProjectLicence {} => licence(None)?,
        Target::Licences {} => licences()?,
        Target::ComponentLicence { id } => licence(Some(id))?,
        Target::AboutLinks {} => Page::new(
            "settings-about-links",
            saved
                .about_links
                .iter()
                .map(|link| {
                    let mut row = Row::new(&link.url, link.label.clone());
                    row.controls.push(Control::Button {
                        label: link.label.clone(),
                        action: Effect::OpenLink { url: link.url.clone() },
                        main: false,
                    });
                    row
                })
                .collect(),
        ),
        Target::AboutVersion {} => {
            let mut page = Page::new(
                "settings-about-title",
                vec![
                    Row::new("version", crate::catalogue::say(None, "settings-about-app-name", &[]))
                        .help(
                            [
                                crate::catalogue::say(None, "settings-about-creator", &[]),
                                crate::catalogue::say(None, "about-mission", &[]),
                            ]
                            .join("\n"),
                        )
                        .value(&saved.version_label)
                        .button(
                            "settings-about-copy-version",
                            Effect::Copy {
                                text: saved.version_label.clone(),
                            },
                        ),
                ],
            );
            page.brand_mark = true;
            page
        }
        Target::Diagnostics {} => Page::new(
            "settings-diagnostics",
            vec![
                Row::new("diagnostics", crate::catalogue::say(None, "settings-diagnostics", &[]))
                    .help(crate::catalogue::say(None, "settings-diagnostics-line", &[]))
                    .button("picker-native-copy-diagnostics", Effect::CopyDiagnostics {}),
            ],
        ),
        Target::PauseAi {} => {
            let (state, action) = if saved.pause_ai {
                ("settings-state-paused", "settings-resume-ai")
            } else {
                ("settings-state-on", "settings-pause-ai")
            };
            Page::new(
                "settings-ai-access",
                vec![
                    Row::new("access", crate::catalogue::say(None, "settings-ai-access", &[]))
                        .key(super::device::PAUSE.key)
                        .help(crate::catalogue::say(None, "settings-pause-ai-line", &[]))
                        .value(crate::catalogue::say(None, state, &[]))
                        .button(action, change(super::device::PAUSE.toggle(!saved.pause_ai))),
                ],
            )
        }
        Target::OnlineServices { .. } => online_services(saved, engine),
        Target::ClearHistory {} => Page::new(
            "settings-clear-history",
            vec![
                Row::new("history", crate::catalogue::say(None, "settings-clear-history", &[]))
                    .help(crate::catalogue::say(None, "settings-clear-history-line", &[]))
                    .button("settings-clear-button", change(Change::ClearHistory {})),
            ],
        ),
        Target::ClearSearchHistory {} => Page::new(
            "settings-clear-search-history",
            vec![
                Row::new(
                    "search-history",
                    crate::catalogue::say(None, "settings-clear-search-history", &[]),
                )
                .help(crate::catalogue::say(None, "settings-clear-search-history-line", &[]))
                .button("settings-clear-button", change(Change::ClearSearchHistory {})),
            ],
        ),
        Target::ResetPickerKeys {} => Page::new(
            "settings-shortcuts",
            vec![
                Row::new("keys", crate::catalogue::say(None, "settings-reset-picker-keys", &[]))
                    .help(crate::catalogue::say(None, "settings-reset-picker-keys-line", &[]))
                    .button("settings-reset-keys-button", change(Change::ResetPickerKeys {})),
            ],
        ),
    };
    if let Some(query) = query.filter(|_| page.search_prompt.is_some() && !catalogue_filtered) {
        let query = query.to_lowercase();
        for group in &mut page.groups {
            group.rows.retain(|row| row.matches(&query));
        }
    }
    if page.search_prompt.is_some() {
        page.groups.retain(|group| !group.rows.is_empty());
        if page.groups.is_empty() {
            page.groups.push(Group {
                title: None,
                rows: vec![Row::new(
                    "empty",
                    crate::catalogue::say(None, "settings-detail-no-results", &[]),
                )],
            });
        }
    }
    Ok(page)
}

/// The system's chooser for one existing file, called and pressed as `words`.
fn picker(entry: SettingsEntry, words: &str, extensions: &[&str]) -> SettingsFilePicker {
    let words = crate::catalogue::say(None, words, &[]);
    SettingsFilePicker {
        kind: SettingsFileKind::Open,
        title: words.clone(),
        button: words,
        extensions: extensions.iter().map(|&extension| extension.to_owned()).collect(),
        name: None,
        entry: Some(entry),
    }
}

/// The system's chooser for a folder, called `title`.
fn folder_picker(entry: SettingsEntry, title: &str) -> Effect {
    Effect::PickFile {
        picker: SettingsFilePicker {
            kind: SettingsFileKind::Folder,
            title: crate::catalogue::say(None, title, &[]),
            ..picker(entry, "settings-choose", &[])
        },
    }
}

fn clear(entry: SettingsEntry) -> Effect {
    change(Change::Enter { entry, text: None })
}

/// An empty field, with a button that sends it.
fn text(entry: SettingsEntry, label: String, placeholder: impl Into<String>) -> Control {
    Control::Text {
        value: String::new(),
        placeholder: placeholder.into(),
        label,
        typed: entry.typed(),
        entry,
        return_to_parent: false,
    }
}

fn secret_entry(account: &str, saved: Result<bool, EngineError>) -> Control {
    let label = if saved == Ok(true) {
        "settings-zotero-web-key-replace"
    } else {
        "settings-zotero-web-key-add"
    };
    text(
        SettingsEntry::Account {
            account: account.to_owned(),
        },
        crate::catalogue::say(None, label, &[]),
        crate::catalogue::say(None, "settings-zotero-web-key-placeholder", &[]),
    )
}

/// One switch per online service, each with a line on what it sends.
fn online_services(saved: &SettingsResult, engine: &crate::Engine) -> Page {
    // Each service waits on Online actions: while it is off, the switches are
    // dimmed, as every row that depends on another switch is.
    let master = saved.preferences.online_actions;
    let rows = crate::online::services()
        .map(|(service, name)| {
            let id = format!("settings-online-service-{name}");
            use crate::online::catalogue_search::{BNF, LAB};
            use ibis_core::contract::settings::OnlineService;
            let config = match service {
                OnlineService::Lab => LAB.destination(engine),
                OnlineService::Bnf => BNF.destination(engine),
                _ => Ok(None),
            };
            let ready = config.is_ok();
            let on = saved.online_services.contains(&service);
            let mut help = crate::catalogue::say(None, &format!("{id}-line"), &[]);
            if service == ibis_core::contract::settings::OnlineService::Crossref {
                help.push(' ');
                help.push_str(&crate::catalogue::say(None, "settings-online-grants", &[]));
            }
            let mut row = Row::new(name, crate::catalogue::say(None, &id, &[]))
                .help(help)
                .key("online_services")
                .toggle(
                    ready && on,
                    (master && ready).then(|| change(Change::SetOnlineService { service, on: !on })),
                );
            row.value = match config {
                Ok(Some(config)) => Some(config.label()),
                Err(_) => Some(crate::catalogue::say(
                    None,
                    "settings-online-service-needs-address",
                    &[],
                )),
                Ok(None)
                    if service == OnlineService::Unpaywall
                        && saved.row_state(SettingsRowId::UnpaywallEmail).is_none() =>
                {
                    Some(crate::catalogue::say(None, "settings-online-service-needs-email", &[]))
                }
                Ok(None) => None,
            };
            row
        })
        .collect();
    let mut page = Page::new("settings-online-services", rows);
    if let Some(path) = engine.settings_path()
        && let Ok(settings) = crate::settings::load(path).cites()
    {
        page.groups.push(university_group(&settings.device));
    }
    let say = |id| crate::catalogue::say(None, id, &[]);
    let mut rows = Vec::new();
    for account in accounts::offered() {
        let key = accounts::read(account.store);
        let saved = key.as_ref().map(Option::is_some).map_err(|e| *e);
        if account.quiet && saved == Ok(false) {
            continue;
        }
        let status = match key {
            Ok(Some(token)) => crate::catalogue::say(
                None,
                "account-identity",
                &[
                    ("name", &say(accounts::status(saved))),
                    ("id", &accounts::key_id(&token)),
                ],
            ),
            _ => say(accounts::status(saved)),
        };
        let mut row = Row::new(account.label, say(account.label))
            .help(say(account.help))
            .value(status);
        row.controls.push(secret_entry(account.name, saved));
        row = row.button(
            "account-manage",
            Effect::OpenLink {
                url: account.manage.into(),
            },
        );
        if saved != Ok(false) {
            row = row.button(
                "settings-zotero-web-forget-button",
                clear(SettingsEntry::Account {
                    account: account.name.to_owned(),
                }),
            );
        }
        rows.push(row);
    }
    page.groups.push(Group {
        title: Some(say("accounts")),
        rows,
    });
    page
}

fn university_group(device: &super::Device) -> Group {
    let word = |id| crate::catalogue::say(None, id, &[]);
    let choose = |decision| change(Change::SetUniversityLibrary { decision });
    let mut rows = Vec::new();
    if device.university_library.as_deref() == Some("off") {
        rows.push(Row::new("university-off", word("university-off")).button("university-change", choose(None)));
    } else if let Some(library) = crate::online::university::Library::offered(device) {
        let confirmed = library.confirmed(device);
        let mut row = Row::new("university", library.label())
            .help(word(if confirmed {
                "university-confirmed"
            } else {
                "university-ask"
            }))
            .key("university_library");
        if !confirmed {
            row = row.button("university-use", choose(Some(library.token)));
        }
        rows.push(row.button("university-skip", choose(Some("off".into()))));
    } else if device.university_domain.is_some() {
        rows.push(Row::new("university-unknown", word("university-unknown")));
    }
    let mut domain = Row::new("university-domain", word("university-domain"))
        .help(word("university-help"))
        .key("university_domain");
    if let Some(value) = device
        .university_domain
        .as_deref()
        .and_then(crate::online::university::domain)
    {
        domain = domain
            .value(value)
            .button("university-clear", clear(SettingsEntry::UniversityDomain {}));
    }
    rows.push(domain);
    let mut entry = Row::new("university-entry", word("university-entry"));
    entry.controls.push(text(
        SettingsEntry::UniversityDomain {},
        word("university-suggest"),
        "campus.example",
    ));
    rows.push(entry);
    Group {
        title: Some(word("university-title")),
        rows,
    }
}

fn install_page() -> Result<Page, EngineError> {
    let (help, effect) = match crate::SYSTEM {
        ibis_core::destination::System::Macos => (
            "settings-install-cli-line",
            folder_picker(SettingsEntry::CliFolder {}, "settings-choose"),
        ),
        ibis_core::destination::System::Windows => (
            "settings-install-cli-windows",
            Effect::InstallUserPath {
                directory: std::env::current_exe()
                    .ok()
                    .and_then(|file| file.parent().map(std::path::Path::to_owned))
                    .ok_or(ErrorCode::SourceUnavailable)?
                    .to_string_lossy()
                    .into_owned(),
            },
        ),
        _ => ("settings-install-cli-linux", clear(SettingsEntry::CliFolder {})),
    };
    Ok(Page::new(
        "settings-install-cli",
        vec![Row::new("install", crate::catalogue::say(None, help, &[])).button("settings-install-cli-button", effect)],
    ))
}

pub(super) fn install_cli(directory: Option<&str>) -> Result<(), EngineError> {
    // `ibis` in their terminal stays the person's own.
    if !ibis_os::paths::may_change_home() {
        return Err(ErrorCode::SourceUnavailable.into());
    }
    #[cfg(unix)]
    {
        use std::{
            io,
            path::{Path, PathBuf},
        };
        let directory = if cfg!(target_os = "macos") {
            let path = directory.map(PathBuf::from).ok_or(ErrorCode::BadInput)?;
            if !path.is_absolute() || !path.is_dir() {
                return Err(ErrorCode::BadInput.into());
            }
            path
        } else {
            if directory.is_some() {
                return Err(ErrorCode::BadInput.into());
            }
            let path = std::env::home_dir()
                .ok_or(ErrorCode::SourceUnavailable)?
                .join(".local/bin");
            std::fs::create_dir_all(&path).map_err(|_| ErrorCode::SourceUnavailable)?;
            path
        };
        let binary = std::env::current_exe().map_err(|_| ErrorCode::SourceUnavailable)?;
        let link = directory.join("ibis");
        match std::os::unix::fs::symlink(&binary, &link) {
            Ok(()) => Ok(()),
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && std::fs::read_link(link).is_ok_and(|target| target == Path::new(&binary)) =>
            {
                Ok(())
            }
            Err(_) => Err(ErrorCode::SourceUnavailable.into()),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = directory;
        Err(ErrorCode::BadInput.into())
    }
}

fn library(saved: &SettingsResult, better_bibtex: &BetterBibtex, allowed: impl FnOnce() -> bool) -> Page {
    let mut rows = vec![];
    if let Some(problem) = saved.backup_folder.as_ref().and_then(|folder| folder.problem.as_ref()) {
        rows.push(
            Row::new("backup-folder-problem", problem.clone())
                .button("settings-backup-folder", navigate(Target::BackupFolder {})),
        );
    }
    let Some(source) = saved.libraries.first() else {
        rows.push(Row::new(
            "source",
            crate::catalogue::say(None, "library-none-chosen", &[]),
        ));
        return Page::new("settings-library-details", rows);
    };
    rows.push(Row::new("source", &source.name).value(&source.status));
    if let Some(file) = &source.file {
        rows.push(Row::new("path", crate::catalogue::say(None, "settings-library-path", &[])).value(file));
        if kept(better_bibtex, Path::new(file)) {
            rows.push(
                Row::new("kept", crate::catalogue::say(None, "settings-library-kept", &[]))
                    .help(crate::catalogue::say(None, "settings-library-kept-line", &[])),
            );
        }
    }
    rows.extend([
        Row::new("include", crate::catalogue::say(None, "settings-library-include", &[]))
            .help(crate::catalogue::say(None, "settings-library-include-line", &[]))
            .key("search_library")
            .toggle(
                saved.preferences.search_library,
                Some(change(Change::Set {
                    key: Preference::SearchLibrary,
                    value: PreferenceValue::Switch(!saved.preferences.search_library),
                })),
            ),
        Row::new("zotero-web", crate::catalogue::say(None, "settings-zotero-web", &[]))
            .help(crate::catalogue::say(None, "settings-zotero-web-line", &[]))
            .key("library.zotero-web")
            .button("settings-zotero-web-set-up", navigate(Target::ZoteroWeb {})),
        local_switch(
            "outside-files",
            &super::device::OUTSIDE,
            saved.outside_files,
            "attachment-text-outside-description",
        ),
    ]);
    if saved.zotero_selection.is_some() {
        let adding = Row::new("adding", crate::catalogue::say(None, "settings-zotero-adding", &[]));
        rows.push(if allowed() {
            adding.help(crate::catalogue::say(None, "ai-add-zotero-authorized", &[]))
        } else {
            adding
                .help(crate::catalogue::say(None, "zotero-asks", &[]))
                .button("ai-add-zotero-authorize", change(Change::AskZotero {}))
        });
        rows.push(
            Row::new("profile", crate::catalogue::say(None, "settings-zotero-profile", &[]))
                .help(crate::catalogue::say(None, "settings-zotero-profile-line", &[]))
                .key("zotero_profile")
                .button("settings-choose", navigate(Target::ZoteroProfile {})),
        );
        rows.push(
            Row::new("groups", crate::catalogue::say(None, "settings-zotero-groups", &[]))
                .help(crate::catalogue::say(None, "settings-zotero-groups-line", &[]))
                .key("library.zotero")
                .button("settings-choose", navigate(Target::ZoteroGroups {})),
        );
        rows.push(local_switch(
            "better-bibtex",
            &super::device::BETTER,
            saved.zotero_better_bibtex,
            "settings-zotero-better-bibtex-line",
        ));
        rows.push(auto_export(better_bibtex));
    }
    Page::new("settings-library-details", rows)
}

/// Whether Better BibTeX rewrites the library file at `file`.
#[allow(clippy::disallowed_methods)]
fn kept(better_bibtex: &BetterBibtex, file: &Path) -> bool {
    ibis_sources::real_path(file).is_ok_and(|file| better_bibtex.keeps(&file))
}

/// How a Zotero user keeps a `.bib` current: with Better BibTeX's automatic
/// export, which Ibis explains and never sets up.
fn auto_export(better_bibtex: &BetterBibtex) -> Row {
    let row = Row::new(
        "auto-export",
        crate::catalogue::say(None, "settings-zotero-auto-export", &[]),
    );
    let how = |row: Row, url: &str| {
        row.button(
            "settings-zotero-auto-export-how",
            Effect::OpenLink { url: url.to_owned() },
        )
    };
    if !better_bibtex.installed && better_bibtex.exports.is_empty() {
        return how(
            row.value(crate::catalogue::say(None, "settings-zotero-auto-export-missing", &[]))
                .help(crate::catalogue::say(
                    None,
                    "settings-zotero-auto-export-missing-line",
                    &[],
                )),
            "https://retorque.re/zotero-better-bibtex/installation/",
        );
    }
    if better_bibtex.exports.is_empty() {
        return how(
            row.value(crate::catalogue::say(None, "settings-zotero-auto-export-none", &[]))
                .help(crate::catalogue::say(
                    None,
                    "settings-zotero-auto-export-none-line",
                    &[],
                )),
            "https://retorque.re/zotero-better-bibtex/exporting/auto/",
        );
    }
    let files = better_bibtex
        .exports
        .iter()
        .map(|path| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
        .collect::<Vec<_>>()
        .join(", ");
    row.value(crate::catalogue::say(None, "settings-zotero-auto-export-on", &[]))
        .help(crate::catalogue::say(
            None,
            "settings-zotero-auto-export-on-line",
            &[("files", &files)],
        ))
}

fn zotero_groups(saved: &SettingsResult, engine: &crate::Engine) -> Result<Page, EngineError> {
    let selected = saved.zotero_selection.as_ref().ok_or(ErrorCode::NotFound)?;
    let group_row = |group: Option<u64>, name, include| {
        let only = usize::from(selected.personal) + selected.groups.len() == 1;
        Row::new(&group.map_or_else(|| "personal".to_owned(), |id| id.to_string()), name)
            .key("library.zotero")
            .toggle(
                include,
                (!include || !only).then(|| {
                    change(Change::SetZoteroLibrary {
                        group,
                        include: !include,
                    })
                }),
            )
    };
    let mut rows = vec![group_row(
        None,
        crate::catalogue::say(None, "settings-zotero-personal", &[]),
        selected.personal,
    )];
    let found = engine.zotero_groups();
    for id in &selected.groups {
        if !found
            .as_ref()
            .is_ok_and(|groups| groups.iter().any(|group| group.id == *id))
        {
            rows.push(group_row(
                Some(*id),
                format!("{} {id}", crate::catalogue::say(None, "settings-zotero-group", &[])),
                true,
            ));
        }
    }
    match found {
        Ok(groups) => rows.extend(
            groups
                .into_iter()
                .map(|group| group_row(Some(group.id), group.name, selected.groups.contains(&group.id))),
        ),
        Err(_) => rows.push(Row::new(
            "unavailable",
            crate::catalogue::say(None, "settings-zotero-groups-unavailable", &[]),
        )),
    }
    Ok(Page::new("settings-zotero-groups", rows).search("settings-list-search"))
}

/// A group's `.bib` at a web address: the one in use, and a field for another.
fn shared_bib(engine: &crate::Engine) -> Page {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let chosen =
        engine.settings_path().and_then(
            |path| match &crate::settings::load(path).cites().ok()?.portable.library {
                Some(crate::settings::LibrarySetting::SharedBib(bib)) => Some(bib.name()),
                _ => None,
            },
        );
    let mut address = Row::new("address", say("settings-shared-bib-address"))
        .help(say("settings-shared-bib-line"))
        .key("library.shared-bib");
    if let Some(chosen) = chosen {
        address = address.value(&chosen);
    }
    address.controls.push(text(
        SettingsEntry::SharedBib {},
        say("settings-shared-bib-use"),
        say("settings-shared-bib-placeholder"),
    ));
    Page::new("settings-shared-bib", vec![address])
}

/// zotero.org libraries, for people who use Zotero without its app: the key,
/// the libraries it reads as switches, and the last sync. Read-only.
fn zotero_web(saved: &SettingsResult, engine: &crate::Engine) -> Page {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let saved_key = engine.zotero_web_key_saved();
    let mut key = Row::new("key", say("settings-zotero-web-key"))
        .help(say("settings-zotero-web-key-line"))
        .value(say(accounts::status(saved_key)));
    key.controls.push(secret_entry(accounts::ZOTERO.name, saved_key));
    let mut rows = vec![
        key,
        Row::new("get-key", say("settings-zotero-web-get-key")).button(
            "settings-zotero-web-get-key-button",
            Effect::OpenLink {
                url: "https://www.zotero.org/settings/keys/new".to_owned(),
            },
        ),
    ];
    let mut groups = Vec::new();
    if saved_key != Ok(false) {
        rows.push(
            Row::new("forget-key", say("settings-zotero-web-forget"))
                .help(say("settings-zotero-web-forget-line"))
                .button(
                    "settings-zotero-web-forget-button",
                    clear(SettingsEntry::Account {
                        account: accounts::ZOTERO.name.to_owned(),
                    }),
                ),
        );
    }
    if saved_key == Ok(true) {
        let chosen: Vec<crate::settings::WebLibrary> = saved
            .zotero_web
            .iter()
            .filter_map(|library| library.parse().ok())
            .collect();
        let chosen = &chosen;
        let only = chosen.len() == 1;
        let switch = |library: crate::settings::WebLibrary, name: String| {
            let on = chosen.contains(&library);
            Row::new(&library.to_string(), name).key("library.zotero-web").toggle(
                on,
                (!on || !only).then(|| {
                    change(Change::SetZoteroWebLibrary {
                        library: library.to_string(),
                        include: !on,
                    })
                }),
            )
        };
        let mut libraries = Vec::new();
        match engine.zotero_web_account(&crate::Cancellation::default()) {
            Ok(account) => {
                libraries.extend(
                    account
                        .libraries
                        .iter()
                        .map(|choice| switch(choice.library, choice.name.clone())),
                );
                for library in chosen {
                    if !account.libraries.iter().any(|choice| choice.library == *library) {
                        libraries.push(switch(*library, library.to_string()));
                    }
                }
            }
            Err(error) => {
                libraries.push(
                    Row::new("unavailable", say("settings-zotero-web-unreachable"))
                        .help(crate::library::LoadError::ZoteroWeb(error).to_string()),
                );
                libraries.extend(chosen.iter().map(|library| switch(*library, library.to_string())));
            }
        }
        groups.push(Group {
            title: Some(say("settings-zotero-web-libraries")),
            rows: std::iter::once(Row::new("libraries-line", say("settings-zotero-web-libraries-line")))
                .chain(libraries)
                .collect(),
        });
        if !chosen.is_empty() {
            let mut sync = Row::new("sync", say("settings-zotero-web-sync"))
                .help(say("settings-zotero-web-sync-line"))
                .button("settings-zotero-web-sync-button", change(Change::SyncZoteroWeb {}));
            match engine.zotero_web_sync(chosen) {
                crate::service::zotero_web::WebSync::Running => {
                    sync = sync.value(say("settings-zotero-web-syncing"));
                    sync.controls.clear();
                }
                crate::service::zotero_web::WebSync::Done { synced_at_ms, failure } => {
                    // The time is the row's value. A separate timestamp would show it twice.
                    let time = synced_at_ms
                        .and_then(|ms| i64::try_from(ms).ok())
                        .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                        .map(|at| {
                            at.to_zoned_datetime(jiff::tz::TimeZone::system())
                                .strftime("%Y-%m-%d %H:%M")
                                .to_string()
                        });
                    let problem = failure.map(|error| say(crate::library::LoadError::ZoteroWeb(error).message_id()));
                    sync = sync.value(match (time, problem) {
                        (Some(time), Some(problem)) => format!("{time}\n{problem}"),
                        (Some(value), None) | (None, Some(value)) => value,
                        (None, None) => say("settings-zotero-web-never"),
                    });
                }
            }
            groups.push(Group {
                title: None,
                rows: vec![sync],
            });
        }
    }
    let mut page = Page::new("settings-zotero-web", rows);
    page.groups.extend(groups);
    page
}

fn profile_choices(
    current: Option<&str>,
    result: Result<SettingsCatalogueResult, EngineError>,
) -> Result<Page, EngineError> {
    let title = "settings-zotero-profile";
    match result {
        Ok(options) => Ok(choices(
            title,
            "zotero_profile",
            "settings-zotero-profile-default",
            current,
            options,
            None,
            |profile| Change::SetZoteroProfile { profile },
        )),
        Err(error) if error.code == ErrorCode::SourceUnavailable => Ok(Page::new(
            title,
            vec![Row::new(
                "unavailable",
                crate::catalogue::say(None, "settings-zotero-profiles-unavailable", &[]),
            )],
        )),
        Err(error) => Err(error),
    }
}

fn choices(
    title: &str,
    key: &str,
    default: &str,
    current: Option<&str>,
    catalogue: SettingsCatalogueResult,
    query: Option<&str>,
    edit: impl Fn(Option<String>) -> Change,
) -> Page {
    let default = Row::new("default", crate::catalogue::say(None, default, &[]))
        .key(key)
        .current(current.is_none())
        .button("settings-detail-select", change(edit(None)));
    let mut rows: Vec<_> = Some(default)
        .filter(|row| query.is_none_or(|query| row.matches(&query.to_lowercase())))
        .into_iter()
        .collect();
    for option in catalogue.options {
        rows.push(
            Row::new(&option.id, &option.label)
                .key(key)
                .current(current == Some(&option.id))
                .button("settings-detail-select", change(edit(Some(option.id)))),
        );
    }
    Page::new(title, rows).search("settings-list-search")
}

fn pinned_styles(saved: &SettingsResult, catalogue: SettingsCatalogueResult) -> Page {
    let rows = catalogue
        .options
        .into_iter()
        .map(|option| {
            let pinned = saved.pinned_styles.iter().any(|style| style.id == option.id);
            Row::new(&option.id, option.label).key("pinned_styles").toggle(
                pinned,
                Some(change(Change::SetPinnedStyle {
                    style: option.id,
                    pinned: !pinned,
                })),
            )
        })
        .collect();
    Page::new("settings-pinned-styles", rows).search("settings-list-search")
}

fn custom_styles(saved: &SettingsResult) -> Page {
    let mut rows = vec![
        Row::new(
            "import",
            crate::catalogue::say(None, "settings-custom-styles-line", &[]),
        )
        .button(
            "settings-custom-style-load",
            Effect::PickFile {
                picker: picker(SettingsEntry::Style {}, "settings-custom-style-load", &["csl"]),
            },
        ),
    ];
    if let Some(directory) = super::custom_styles::directory().filter(|path| path.is_dir()) {
        rows.push(
            Row::new(
                "folder",
                crate::catalogue::say(None, "settings-custom-style-folder", &[]),
            )
            .button(
                "settings-open-folder",
                Effect::Reveal {
                    path: directory.to_string_lossy().into_owned(),
                },
            ),
        );
    }
    for style in super::custom_styles::list() {
        let pinned = saved.pinned_styles.iter().any(|item| item.id == style.id);
        rows.push(Row::new(&style.id, style.name).key("pinned_styles").toggle(
            pinned,
            Some(change(Change::SetPinnedStyle {
                style: style.id,
                pinned: !pinned,
            })),
        ));
    }
    Page::new("settings-custom-styles", rows)
}

fn projects(saved: &SettingsResult) -> Page {
    let mut rows: Vec<_> = saved
        .projects
        .iter()
        .map(|project| {
            let mut row = Row::new(&format!("project/{}", project.name), &project.name).button(
                "settings-connection-open",
                navigate(Target::Project {
                    name: project.name.clone(),
                }),
            );
            row.value = project.format.as_ref().map(|format| format.label.clone());
            row.help.clone_from(&project.bibliography);
            row
        })
        .collect();
    let mut add = Row::new("add", crate::catalogue::say(None, "settings-project-name", &[]))
        .help(crate::catalogue::say(None, "settings-projects-line", &[]));
    add.controls.push(text(
        SettingsEntry::ProjectName { existing: None },
        crate::catalogue::say(None, "settings-project-add", &[]),
        String::new(),
    ));
    rows.push(add);
    Page::new("settings-projects", rows)
}

/// One project. Every row saves by itself, so nothing waits for a Save button.
fn project(saved: &SettingsResult, name: &str) -> Result<Page, EngineError> {
    let project = found_project(saved, name)?;
    let words = |id| crate::catalogue::say(None, id, &[]);
    let mut title = Row::new("name", words("settings-project-name"));
    title.controls.push(Control::Text {
        value: name.to_owned(),
        placeholder: String::new(),
        label: words("settings-project-save"),
        typed: SettingsTextKind::Plain,
        entry: SettingsEntry::ProjectName {
            existing: Some(name.to_owned()),
        },
        // This page is known by the old name.
        return_to_parent: true,
    });
    let target = Target::ProjectFormat { name: name.to_owned() };
    let mut format = Row::new("format", words("settings-project-format")).button("settings-choose", navigate(target));
    format.value = project.format.as_ref().map(|format| format.label.clone());
    let mut file = Row::new("bibliography", words("settings-project-bibliography"));
    let bibliography = || SettingsEntry::ProjectFile { name: name.to_owned() };
    file.value.clone_from(&project.bibliography);
    if file.value.is_some() {
        file = file.button("settings-project-clear-bibliography", clear(bibliography()));
    } else {
        file = file.value(words("settings-project-bibliography-none"));
    }
    file = file.button(
        "settings-project-choose-bibliography",
        Effect::PickFile {
            picker: SettingsFilePicker {
                button: words("settings-choose"),
                ..picker(bibliography(), "settings-project-choose-bibliography", &["bib"])
            },
        },
    );
    let mut rows = vec![title, format, file];
    if project.bibliography.is_some() {
        let on = project.append_to_bibliography;
        let turn = Change::SetProjectAppend {
            name: name.to_owned(),
            enabled: !on,
        };
        rows.push(Row::new("append", words("settings-project-append-bibliography")).toggle(on, Some(change(turn))));
    }
    rows.push(Row::new("remove", words("settings-project-remove")).button(
        "settings-project-remove",
        Effect::Change {
            request: Change::RemoveProject { name: name.to_owned() },
            return_to_parent: true,
        },
    ));
    let mut page = Page::new("settings-projects", rows);
    page.title = name.to_owned();
    Ok(page)
}

fn found_project<'a>(saved: &'a SettingsResult, name: &str) -> Result<&'a SettingsProject, EngineError> {
    let project = saved.projects.iter().find(|project| project.name == name);
    Ok(project.ok_or(ErrorCode::NotFound)?)
}

fn project_formats(saved: &SettingsResult, name: String, query: Option<String>) -> Result<Page, EngineError> {
    let now = found_project(saved, &name)?
        .format
        .as_ref()
        .map(|format| format.id.as_str());
    let rows = settings_catalogue_with(SettingsCatalogueRequest::AppFormats { query }, now)?
        .options
        .into_iter()
        .map(|option| {
            Row::new(&option.id, option.label)
                .current(now == Some(option.id.as_str()))
                .button(
                    "settings-detail-select",
                    Effect::Change {
                        request: Change::SetProjectFormat {
                            name: name.clone(),
                            format: option.id,
                        },
                        return_to_parent: true,
                    },
                )
        })
        .collect();
    Ok(Page::new("settings-project-format", rows).search("settings-list-search"))
}

fn app_formats(saved: &SettingsResult, app: AppId, query: Option<String>) -> Result<Page, EngineError> {
    let format = saved
        .app_formats
        .iter()
        .find(|item| item.app == app)
        .ok_or(ErrorCode::NotFound)?;
    let known = crate::outputs::find(&format.format.id).ok_or(ErrorCode::NotFound)?;
    let kind = crate::format::kind_of(&known.output);
    let rows = settings_catalogue_with(
        SettingsCatalogueRequest::AppFormats { query },
        [format.format.id.as_str()],
    )?
    .options
    .into_iter()
    .filter(|option| {
        crate::outputs::find(&option.id).is_some_and(|entry| crate::format::kind_of(&entry.output) == kind)
    })
    .map(|option| {
        Row::new(&option.id, option.label)
            .key("app_outputs")
            .current(format.format.id == option.id)
            .button(
                "settings-detail-select",
                change(Change::SetAppFormat {
                    app: app.clone(),
                    format: Some(option.id),
                }),
            )
    })
    .collect();
    Ok(Page::new("settings-app-formats", rows).search("settings-list-search"))
}

fn remembered(saved: &SettingsResult, target: Option<AppId>) -> Result<Page, EngineError> {
    use std::collections::BTreeMap;
    let mut apps = BTreeMap::<_, (Option<&SettingsAppFormat>, Option<&AppDelivery>)>::new();
    for format in &saved.app_formats {
        apps.entry((format.app.system, format.app.normalized())).or_default().0 = Some(format);
    }
    for delivery in &saved.app_deliveries {
        apps.entry((crate::SYSTEM, delivery.app.clone())).or_default().1 = Some(delivery);
    }
    let name = |format: Option<&SettingsAppFormat>, delivery: Option<&AppDelivery>| {
        format
            .map(|format| format.name.clone())
            .or_else(|| delivery.map(|delivery| delivery.name.clone()))
    };
    if let Some(app) = target {
        let (format, delivery) = apps
            .remove(&(app.system, app.normalized()))
            .ok_or(ErrorCode::NotFound)?;
        let mut rows = Vec::new();
        if let Some(delivery) = delivery {
            let mut row = Row::new("delivery", crate::catalogue::say(None, "settings-app-delivery", &[]))
                .help(crate::catalogue::say(None, "settings-app-delivery-line", &[]));
            if delivery.can_paste {
                let options = [
                    ("paste", "picker-native-paste", AppPaste::Paste),
                    ("copy-only", "settings-app-delivery-copy-only", AppPaste::CopyOnly),
                ];
                row.controls.push(Control::Choice {
                    selected: options
                        .iter()
                        .find(|(_, _, choice)| *choice == delivery.choice)
                        .map_or_else(String::new, |(id, _, _)| (*id).to_owned()),
                    options: options
                        .into_iter()
                        .map(|(id, label, choice)| SettingsDetailChoice {
                            id: id.to_owned(),
                            label: crate::catalogue::say(None, label, &[]),
                            action: change(Change::SetAppDelivery {
                                app: delivery.app.clone(),
                                choice: Some(choice),
                            }),
                        })
                        .collect(),
                });
            } else {
                row.value = Some(crate::catalogue::say(None, "settings-app-delivery-copy-only", &[]));
            }
            rows.push(row);
        }
        if let Some(format) = format {
            rows.push(
                Row::new("format", crate::catalogue::say(None, "settings-app-formats", &[]))
                    .value(&format.format.label)
                    .key("app_outputs")
                    .button(
                        "settings-choose",
                        navigate(Target::AppFormat {
                            app: format.app.clone(),
                        }),
                    ),
            );
        }
        rows.push(
            Row::new("forget", crate::catalogue::say(None, "settings-app-forget", &[])).button(
                "settings-app-delivery-forget",
                Effect::Change {
                    request: Change::ForgetApp { app },
                    return_to_parent: true,
                },
            ),
        );
        let mut page = Page::new("settings-remembered", rows);
        if let Some(name) = name(format, delivery) {
            page.title = name;
        }
        return Ok(page);
    }
    let mut rows: Vec<_> = apps
        .into_iter()
        .filter_map(|((system, id), (format, delivery))| {
            let app = AppId { system, id };
            Some(
                Row::new(&format!("{system:?}/{}", app.id), name(format, delivery)?)
                    .button(
                        "settings-connection-open",
                        navigate(Target::RememberedApp { app: app.clone() }),
                    )
                    .button("settings-app-delivery-forget", change(Change::ForgetApp { app })),
            )
        })
        .collect();
    rows.sort_by(|a, b| {
        a.label
            .to_lowercase()
            .cmp(&b.label.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    if rows.is_empty() {
        rows.push(Row::new(
            "empty",
            crate::catalogue::say(None, "settings-remembered-empty", &[]),
        ));
    }
    Ok(Page::new("settings-remembered", rows).search("settings-list-search"))
}

pub(crate) fn assistant_grants(result: SettingsAiResult, engine: &crate::Engine) -> Page {
    assistant_list(result, true, engine)
}

fn assistant_list(result: SettingsAiResult, grants_only: bool, engine: &crate::Engine) -> Page {
    let mut rows = Vec::new();
    for app in &result.apps {
        let open = || navigate(Target::Assistant { id: app.id.clone() });
        let row = |kind, label: &str, granted| {
            Row::new(&format!("{}/{kind}", app.id), label)
                .help(&app.name)
                .grant(granted)
                .button("settings-connection-open", open())
        };
        if grants_only {
            if result.paused || !app.connected {
                continue;
            }
            if app.search_enabled {
                rows.push(row("search", &result.search, app.search_grant));
            }
            if app.adding_enabled {
                rows.push(row("adding", &crate::catalogue::say(None, "ai-add-setting", &[]), None));
            }
            if app.edit_grant.is_some() {
                rows.push(row(
                    "edits",
                    &crate::catalogue::say(None, "ai-edit-setting", &[]),
                    app.edit_grant,
                ));
            }
            if app.outputs_enabled {
                rows.push(row(
                    "outputs",
                    &crate::catalogue::say(None, "ai-apps-propose-outputs", &[]),
                    app.outputs_grant,
                ));
            }
            for library in app
                .libraries
                .iter()
                .filter(|library| library.grant != SettingsAttachmentGrant::Off)
            {
                rows.push(
                    row(library.id.as_str(), &result.attachments, library.granted)
                        .value([app.name.as_str(), library.name.as_str()].join(" · ")),
                );
            }
            if app.highlights_enabled {
                rows.push(row(
                    "highlights",
                    &crate::catalogue::say(None, "ai-apps-highlights", &[]),
                    app.highlights_grant,
                ));
            }
        } else {
            let button = if app.preview.is_some() {
                "ai-apps-connect"
            } else {
                "settings-connection-open"
            };
            let mut app_row = Row::new(&app.id, &app.name).help(&app.status).button(button, open());
            app_row.timestamp = app.activity.first().map(|request| request.time);
            rows.push(app_row);
        }
    }
    if rows.is_empty() {
        rows.push(Row::new(
            "empty",
            crate::catalogue::say(
                None,
                if grants_only && result.paused {
                    "settings-ai-paused"
                } else if grants_only {
                    "settings-permission-ai-needed"
                } else {
                    "ai-apps-empty"
                },
                &[],
            ),
        ));
    }
    if !grants_only {
        rows.push(
            Row::new("manual-adding", crate::catalogue::say(None, "ai-add-manual", &[]))
                .help(crate::catalogue::say(None, "ai-add-setting-line", &[]))
                .toggle(
                    result.manual_adding,
                    (!result.paused).then(|| {
                        change(Change::SetAiAdding {
                            app: crate::settings::agent_access::MANUAL.into(),
                            enabled: !result.manual_adding,
                        })
                    }),
                ),
        );
        rows.push(
            Row::new(
                "manual-highlights",
                crate::catalogue::say(None, "ai-apps-highlights-manual", &[]),
            )
            .help(crate::catalogue::say(None, "ai-apps-highlights-line", &[]))
            .toggle(
                result.manual_highlights,
                (!result.paused).then(|| {
                    change(Change::SetAiHighlights {
                        app: crate::settings::agent_access::MANUAL.into(),
                        enabled: !result.manual_highlights,
                    })
                }),
            ),
        );
        let mut refresh = Row::new("refresh", crate::catalogue::say(None, "ai-apps-refresh-label", &[]))
            .button("ai-apps-refresh", Effect::Refresh {});
        if let Ok(store) = engine.project_store()
            && let count @ 1.. = store.to_confirm()
            && let Some(line) = crate::catalogue::counted("ai-add-to-confirm", &[], &[("count", count)])
        {
            refresh = refresh.help(line);
        }
        rows.push(refresh);
        let mut setup = Row::new("setup", crate::catalogue::say(None, "ai-apps-manual-setup", &[]));
        if let Some(text) = &result.setup {
            setup = setup
                .help(crate::catalogue::say(None, "ai-apps-setup-description", &[]))
                .button("ai-apps-copy", Effect::Copy { text: text.clone() });
        } else {
            setup = setup.help(crate::catalogue::say(None, "ai-apps-setup-unavailable", &[]));
        }
        rows.push(setup);
    }
    let mut page = Page::new("settings-ai-apps", rows);
    let rows = if grants_only {
        result
            .libraries
            .iter()
            .filter(|library| !result.paused && library.grant != SettingsAttachmentGrant::Off)
            .map(|library| {
                Row::new(library.id.as_str(), &library.name)
                    .grant(library.granted)
                    .button(
                        "settings-connection-open",
                        Effect::Page {
                            page: SettingsPageId::Ai,
                        },
                    )
            })
            .collect()
    } else {
        result
            .libraries
            .iter()
            .map(|library| attachment_row(&result, library, None, true))
            .collect()
    };
    let group = Group {
        title: Some(crate::catalogue::say(None, "ai-apps-attachment-defaults", &[])),
        rows,
    };
    if !group.rows.is_empty() {
        page.groups.push(group);
    }
    page
}

fn attachment_row(result: &SettingsAiResult, library: &SettingsAiLibrary, app: Option<&str>, editable: bool) -> Row {
    use SettingsAttachmentGrant as Grant;
    let label = match library.grant {
        Grant::Off => result.off.as_str(),
        Grant::Once => result.allow_once.as_str(),
        Grant::Remember => result.remember.as_str(),
    };
    let key = app.map_or_else(
        || "attachment_text".to_owned(),
        |app| format!("ai_grants.{app}.attachment_text.{}.grant", library.id.as_str()),
    );
    let mut row = Row::new(library.id.as_str(), &result.attachments)
        .help(&library.name)
        .key(&key)
        .grant(library.granted);
    if !editable {
        return row.value(label);
    }
    let selected = |grant| match grant {
        Some(Grant::Off) => "off",
        Some(Grant::Once) => "once",
        Some(Grant::Remember) => "remember",
        None => "default",
    };
    let option = |grant, label: String| SettingsDetailChoice {
        id: selected(grant).to_owned(),
        label,
        action: change(Change::SetAttachmentText {
            app: app.map(str::to_owned),
            library: library.id.clone(),
            grant,
        }),
    };
    let mut options = Vec::new();
    if app.is_some() {
        options.push(option(None, crate::catalogue::say(None, "ai-apps-use-default", &[])));
        if library.override_grant.is_none() {
            row = row.value(label);
        }
    }
    options.extend([
        option(Some(Grant::Off), result.off.clone()),
        option(Some(Grant::Once), result.allow_once.clone()),
        option(Some(Grant::Remember), result.remember.clone()),
    ]);
    row.controls.push(Control::Choice {
        selected: selected(if app.is_some() {
            library.override_grant
        } else {
            Some(library.grant)
        })
        .to_owned(),
        options,
    });
    row
}

fn assistant(mut result: SettingsAiResult, id: &str, online: bool) -> Result<Page, EngineError> {
    let index = result
        .apps
        .iter()
        .position(|app| app.id == id)
        .ok_or(ErrorCode::NotFound)?;
    let app = result.apps.swap_remove(index);
    let mut status = Row::new("connection", &app.name).help(if result.paused {
        format!(
            "{} {}",
            app.status,
            crate::catalogue::say(None, "settings-ai-paused", &[])
        )
    } else {
        app.status
    });
    status.value = app.preview;
    if let Some(action) = app.action {
        status.controls.push(Control::Button {
            label: action.label,
            action: Effect::Agent {
                request: action.request,
            },
            main: true,
        });
    }
    if let Some(path) = app.config {
        status.controls.push(Control::Button {
            label: result.reveal.clone(),
            action: Effect::Reveal { path },
            main: false,
        });
    }
    let mut page = Page {
        title: app.name,
        // A short page: Settings' own search already finds its rows.
        search_prompt: None,
        brand_mark: false,
        groups: vec![Group {
            title: None,
            rows: vec![status],
        }],
    };
    if app.connected && app.managed {
        page.groups[0].rows.push(
            Row::new("adding", crate::catalogue::say(None, "ai-add-setting", &[]))
                .help(crate::catalogue::say(None, "ai-add-setting-line", &[]))
                .key(&format!("ai_grants.{id}.adding_denied"))
                .toggle(
                    app.adding_enabled,
                    (!result.paused && app.search_enabled).then(|| {
                        change(Change::SetAiAdding {
                            app: id.to_owned(),
                            enabled: !app.adding_enabled,
                        })
                    }),
                ),
        );
    }
    if app.connected {
        let mut search = Row::new("search", &result.search)
            .key("ai_search_denied")
            .grant(app.search_grant)
            .toggle(
                app.search_enabled,
                (app.managed && !result.paused).then(|| {
                    change(Change::SetAiSearch {
                        app: id.to_owned(),
                        enabled: !app.search_enabled,
                    })
                }),
            );
        if !app.managed {
            search.help = Some(result.connect_for_controls.clone());
        }
        let mut rows = vec![search];
        if app.managed
            && let Some(library) = app.edit_library
        {
            rows.push(
                Row::new("edits", crate::catalogue::say(None, "ai-edit-setting", &[]))
                    .help(crate::catalogue::say(None, "ai-edit-setting-line", &[]))
                    .grant(app.edit_grant)
                    .key(&format!("ai_grants.{id}.edits"))
                    .toggle(
                        app.edit_grant.is_some(),
                        (!result.paused && app.search_enabled).then(|| {
                            change(Change::SetAiEdits {
                                app: id.to_owned(),
                                library,
                                enabled: app.edit_grant.is_none(),
                            })
                        }),
                    ),
            );
        }
        rows.push(
            Row::new("outputs", crate::catalogue::say(None, "ai-apps-propose-outputs", &[]))
                .help(crate::catalogue::say(None, "ai-apps-propose-outputs-line", &[]))
                .grant(app.outputs_grant)
                .key(&format!("ai_grants.{id}.outputs_denied"))
                .toggle(
                    app.outputs_enabled,
                    (app.managed && !result.paused && app.search_enabled).then(|| {
                        change(Change::SetAiOutputs {
                            app: id.to_owned(),
                            enabled: !app.outputs_enabled,
                        })
                    }),
                ),
        );
        rows.push(
            Row::new("online", &result.online)
                .help(crate::catalogue::say(None, "ai-apps-online-line", &[]))
                .key("online_actions")
                .value(crate::catalogue::say(
                    None,
                    if online && !result.paused {
                        "settings-permission-on"
                    } else {
                        "settings-permission-off"
                    },
                    &[],
                ))
                .button(
                    "settings-permission-online",
                    Effect::Page {
                        page: SettingsPageId::Libraries,
                    },
                ),
        );
        rows.extend(
            app.libraries
                .iter()
                .map(|library| attachment_row(&result, library, Some(id), app.managed && app.search_enabled)),
        );
        rows.push(
            Row::new("highlights", crate::catalogue::say(None, "ai-apps-highlights", &[]))
                .help(crate::catalogue::say(None, "ai-apps-highlights-line", &[]))
                .grant(app.highlights_grant)
                .key(&format!("ai_grants.{id}.highlights"))
                .toggle(
                    app.highlights_enabled,
                    (app.managed && !result.paused && app.search_enabled).then(|| {
                        change(Change::SetAiHighlights {
                            app: id.to_owned(),
                            enabled: !app.highlights_enabled,
                        })
                    }),
                ),
        );
        page.groups.push(Group { title: None, rows });
    }
    let mut activity = vec![
        Row::new("log", result.queries)
            .key(super::device::QUERY_LOG.key)
            .toggle(
                result.log_queries,
                Some(change(super::device::QUERY_LOG.toggle(!result.log_queries))),
            ),
    ];
    if app.activity.is_empty() && app.search_enabled && !result.paused {
        activity.push(
            Row::new("test", crate::catalogue::say(None, "ai-apps-test", &[]))
                .help(crate::catalogue::say(None, "ai-apps-test-help", &[]))
                .button(
                    "picker-native-copy",
                    Effect::Copy {
                        text: crate::catalogue::say(None, "ai-apps-test-prompt", &[]),
                    },
                ),
        );
    }
    if !app.activity.is_empty() {
        activity.push(Row::new("clear", &result.clear).controls(vec![Control::Button {
            label: result.clear,
            action: change(Change::ClearAiActivity { app: id.to_owned() }),
            main: false,
        }]));
    }
    for (index, event) in app.activity.into_iter().enumerate() {
        let result_word = crate::catalogue::say(
            None,
            if event.succeeded {
                "ai-apps-success"
            } else {
                "ai-apps-failure"
            },
            &[],
        );
        let mut row = Row::new(&format!("event-{index}"), format!("{} · {result_word}", event.tool));
        row.help = event.library.map(|id| {
            result
                .libraries
                .iter()
                .find(|library| library.id == id)
                .map_or_else(|| id.as_str().to_owned(), |library| library.name.clone())
        });
        row.value = event.query;
        row.timestamp = Some(event.time);
        activity.push(row);
    }
    page.groups.push(Group {
        title: Some(result.recent),
        rows: activity,
    });
    Ok(page)
}

pub(super) fn backup_picker(importing: bool) -> SettingsFilePicker {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    if importing {
        SettingsFilePicker {
            title: say("settings-import"),
            ..picker(SettingsEntry::ImportSettings {}, "settings-import-button", &["json"])
        }
    } else {
        let today = crate::online::today();
        SettingsFilePicker {
            kind: SettingsFileKind::Save,
            title: say("settings-export"),
            name: Some(format!("ibis-settings-{today}.json")),
            ..picker(
                SettingsEntry::ExportSettings {
                    replace: !cfg!(target_os = "macos"),
                },
                "settings-export-button",
                &["json"],
            )
        }
    }
}

fn backup(importing: bool) -> Page {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let picker = backup_picker(importing);
    let (title, help, button) = if importing {
        (
            "settings-import",
            "settings-import-confirm-line",
            "settings-import-button",
        )
    } else {
        ("settings-export", "settings-export-line", "settings-export-button")
    };
    Page::new(
        title,
        vec![Row::new("backup", say(help)).button(button, Effect::PickFile { picker })],
    )
}

/// The `.bib` Ibis keeps of the open libraries: which file, how the last
/// write went, and how to change or stop it.
fn kept_bib(saved: &SettingsResult) -> Page {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let choose = Effect::PickFile {
        picker: SettingsFilePicker {
            kind: SettingsFileKind::Save,
            name: Some("Library.bib".into()),
            ..picker(SettingsEntry::KeptBib {}, "settings-kept-bib-choose", &["bib"])
        },
    };
    let Some(file) = saved.kept_bib.as_deref() else {
        return Page::new(
            "settings-kept-bib",
            vec![
                Row::new("file", say("settings-kept-bib-none"))
                    .help(say("settings-kept-bib-help"))
                    .main_button("settings-kept-bib-choose", choose),
            ],
        );
    };
    let path = Path::new(file);
    let name = path
        .file_name()
        .map_or_else(|| file.to_owned(), |name| name.to_string_lossy().into_owned());
    let mut row = Row::new("file", name).button("settings-kept-bib-change", choose);
    row.help = path.parent().map(|folder| folder.display().to_string());
    let outcome = crate::kept::outcome(path);
    let at = outcome
        .as_ref()
        .map(|outcome| outcome.at)
        .or_else(|| crate::kept::written(path));
    row.timestamp = at
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_secs());
    if let Some(outcome) = &outcome {
        row = row.value(kept_bib_outcome(outcome));
    } else if at.is_none() {
        row = row.value(say("settings-kept-bib-waiting"));
    }
    let stop = Row::new("stop", say("settings-kept-bib-stop-line"))
        .button("settings-kept-bib-stop", clear(SettingsEntry::KeptBib {}));
    let mut rows = vec![row];
    if let Some(changed) = outcome.and_then(|outcome| outcome.changed) {
        let confirm = changed.changes.confirm;
        rows.push(
            Row::new("changed", say("settings-kept-bib-review"))
                .value(changed.changes.summary)
                .help(say("settings-kept-bib-replace-line"))
                .button("settings-kept-bib-replace", change(Change::ReplaceKeptBib { confirm }))
                .button("settings-open-folder", Effect::Reveal { path: file.to_owned() }),
        );
    }
    rows.push(stop);
    Page::new("settings-kept-bib", rows)
}

fn kept_bib_outcome(outcome: &crate::kept::Outcome) -> String {
    use ibis_core::contract::ErrorReason;
    let Some(error) = &outcome.error else {
        return crate::catalogue::counted(
            "settings-kept-bib-written",
            &[],
            &[("references", outcome.references), ("left", outcome.left_out)],
        )
        .unwrap_or_default();
    };
    let id = match error.reason {
        Some(ErrorReason::DestinationExists) => "settings-kept-bib-not-ours",
        Some(ErrorReason::DestinationChanged) => "settings-kept-bib-changed",
        Some(ErrorReason::ZoteroNeedsOpening) => "settings-kept-bib-open-zotero",
        Some(ErrorReason::DestinationUnwritable) => "settings-kept-bib-unwritable",
        _ => "settings-kept-bib-failed",
    };
    crate::catalogue::say(None, id, &[])
}

/// The backup folder, and a copy another computer kept there for review:
/// each change before and after, then Apply or Keep Mine.
fn backup_folder(saved: &SettingsResult) -> Page {
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let folder = saved.backup_folder.as_ref();
    let mut row = Row::new("backup-folder", say("settings-backup-folder"))
        .value(folder.map_or_else(|| say("settings-backup-folder-none"), |folder| folder.name.clone()))
        .help(say("settings-backup-folder-line"))
        .key("backup_folder")
        .button(
            if folder.is_some() {
                "settings-backup-folder-change"
            } else {
                "settings-backup-folder-choose"
            },
            folder_picker(SettingsEntry::BackupFolder {}, "settings-backup-folder"),
        );
    if folder.is_some() {
        row = row.button("settings-backup-folder-stop", clear(SettingsEntry::BackupFolder {}));
    }
    let mut page = Page::new("settings-backup-folder", vec![row]);
    // What keeps the copy from being read is a status of its own, above the
    // folder, not the folder row's description.
    if let Some(problem) = folder.and_then(|folder| folder.problem.clone()) {
        page.groups.insert(
            0,
            Group {
                title: None,
                rows: vec![Row::new("backup-folder-problem", problem)],
            },
        );
    }
    if let Some(offer) = folder.and_then(|folder| folder.offer.as_ref()) {
        let mut rows: Vec<_> = offer
            .changes
            .iter()
            .enumerate()
            .map(|(index, item)| {
                Row::new(&format!("change-{index}"), item.setting.clone()).value(crate::catalogue::say(
                    None,
                    "settings-backup-change",
                    &[("from", &item.from), ("to", &item.to)],
                ))
            })
            .collect();
        let mut decide = Row::new("decide", say("settings-backup-review"))
            .help(say("settings-backup-review-line"))
            .main_button(
                "settings-backup-apply",
                change(Change::ApplyFolderBackup {
                    identity: offer.identity.clone(),
                }),
            )
            .button(
                "settings-backup-keep-mine",
                change(Change::KeepMySettings {
                    identity: offer.identity.clone(),
                }),
            );
        decide.timestamp = Some(offer.saved_at).filter(|time| *time > 0);
        rows.push(decide);
        page.groups.push(Group {
            title: Some(offer.text.clone()),
            rows,
        });
    }
    page
}

fn licences() -> Result<Page, EngineError> {
    let rows = crate::about::licences(crate::about::LicencesRequest::List {})?
        .components
        .into_iter()
        .map(|item| {
            Row::new(&item.id, item.name)
                .help([item.version, item.expression].join(" · "))
                .button(
                    "settings-view-licence",
                    navigate(Target::ComponentLicence { id: item.id }),
                )
        })
        .collect();
    Ok(Page::new("settings-about-open-source", rows).search("settings-licences-search"))
}

fn licence(id: Option<String>) -> Result<Page, EngineError> {
    let request = id.map_or(crate::about::LicencesRequest::Project {}, |component| {
        crate::about::LicencesRequest::View { component }
    });
    let reply = crate::about::licences(request)?;
    let info = reply.components.first();
    let mut page = Page::new(
        "settings-about-licence",
        vec![
            Row::new(
                "licence",
                info.map_or_else(|| crate::about::LICENCE.to_owned(), |item| item.expression.clone()),
            )
            .value(
                reply
                    .text
                    .unwrap_or_else(|| crate::catalogue::say(None, "settings-licence-no-text", &[])),
            ),
        ],
    );
    if let Some(info) = info {
        page.title.clone_from(&info.name);
    }
    Ok(page)
}

impl Page {
    pub(crate) fn has_grants(&self) -> bool {
        self.groups
            .iter()
            .flat_map(|group| &group.rows)
            .any(|row| row.id != "empty")
    }

    pub(crate) fn new(title: &str, rows: Vec<Row>) -> Self {
        Self {
            title: crate::catalogue::say(None, title, &[]),
            search_prompt: None,
            brand_mark: false,
            groups: vec![Group { title: None, rows }],
        }
    }

    fn search(mut self, prompt: &str) -> Self {
        self.search_prompt = Some(crate::catalogue::say(None, prompt, &[]));
        self
    }
}

impl Row {
    pub(crate) fn new(id: &str, label: impl Into<String>) -> Self {
        Self {
            id: id.to_owned(),
            label: label.into(),
            help: None,
            value: None,
            settings_key: None,
            timestamp: None,
            controls: Vec::new(),
        }
    }

    pub(crate) fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    pub(crate) fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    fn current(self, current: bool) -> Self {
        if current {
            self.value(crate::catalogue::say(None, "settings-detail-selected", &[]))
        } else {
            self
        }
    }

    fn grant(mut self, granted: Option<SettingsGrantAttribution>) -> Self {
        if let Some(granted) = granted {
            self.timestamp = Some(granted.time);
            let actor = crate::catalogue::say(
                None,
                match granted.by {
                    SettingsGrantActor::Settings => "ai-apps-granted-settings",
                    SettingsGrantActor::CommandLine => "ai-apps-granted-cli",
                },
                &[],
            );
            self.help = Some(
                self.help
                    .map_or_else(|| actor.clone(), |help| [help, actor.clone()].join(" · ")),
            );
        }
        self
    }

    fn key(mut self, key: &str) -> Self {
        self.settings_key = Some(key.to_owned());
        self
    }

    pub(crate) fn button(mut self, label: &str, action: Effect) -> Self {
        self.controls.push(Control::Button {
            label: crate::catalogue::say(None, label, &[]),
            action,
            main: false,
        });
        self
    }

    /// The page's one main action, shown in the accent colour.
    pub(crate) fn main_button(mut self, label: &str, action: Effect) -> Self {
        self.controls.push(Control::Button {
            label: crate::catalogue::say(None, label, &[]),
            action,
            main: true,
        });
        self
    }

    fn toggle(mut self, on: bool, action: Option<Effect>) -> Self {
        self.controls.push(Control::Toggle { on, action });
        self
    }

    fn controls(mut self, controls: Vec<Control>) -> Self {
        self.controls = controls;
        self
    }

    fn matches(&self, query: &str) -> bool {
        let fields = [
            Some(self.label.as_str()),
            self.help.as_deref(),
            self.settings_key.as_deref(),
            Some(self.id.as_str()),
        ];
        query
            .split_whitespace()
            .all(|term| fields.iter().flatten().any(|field| field.to_lowercase().contains(term)))
    }
}

pub(crate) fn change(request: Change) -> Effect {
    Effect::Change {
        request,
        return_to_parent: false,
    }
}

fn navigate(target: Target) -> Effect {
    Effect::Navigate { target }
}

#[test]
fn about_copies_the_displayed_version_and_opens_notices_by_name_version_and_licence() {
    let directory = tempfile::tempdir().unwrap();
    let owner = super::Owner::open(directory.path().join("settings.json"));
    let engine = crate::Engine::new().unwrap();
    let page = |target, query| {
        let saved = super::native::read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        read(
            SettingsDetailRequest { target, query },
            &saved,
            &[],
            &engine,
            || unreachable!(),
        )
        .unwrap()
    };
    let about = page(Target::AboutVersion {}, None);
    let version = &about.groups[0].rows[0];
    assert!(
        matches!(&version.controls[0], Control::Button { action: Effect::Copy { text }, .. }
        if !text.is_empty() && Some(text) == version.value.as_ref())
    );

    let list = page(Target::Licences {}, None);
    let item = &list.groups[0].rows[0];
    let query = format!("{} {}", item.label.to_uppercase(), item.help.as_deref().unwrap());
    let matches = page(Target::Licences {}, Some(query));
    let found = matches.groups[0].rows.iter().find(|row| row.id == item.id).unwrap();
    let notice = page(Target::ComponentLicence { id: found.id.clone() }, None);
    assert_eq!(notice.title, item.label);
    assert!(
        notice.groups[0].rows[0]
            .value
            .as_ref()
            .is_some_and(|text| !text.is_empty())
    );
}

#[cfg(test)]
mod tests {
    use super::{BetterBibtex, auto_export, kept};
    use ibis_core::contract::settings::{SettingsDetailAction as Effect, SettingsDetailControl as Control};

    #[test]
    fn absent_zotero_explains_profile_discovery() {
        let page = super::profile_choices(None, Err(super::ErrorCode::SourceUnavailable.into())).unwrap();
        let notice = &page.groups[0].rows[0];
        assert!(notice.label.contains("Zotero"));
        assert!(notice.controls.is_empty());
        assert!(super::profile_choices(None, Err(super::ErrorCode::BadInput.into())).is_err());
    }

    #[test]
    fn library_details_never_change_the_startup_path() {
        use crate::settings::{Owner, native::read_settings};
        use ibis_core::contract::{picker::PickerFix, settings::*};
        let dir = tempfile::tempdir().unwrap();
        let owner = Owner::open(dir.path().join("settings.json"));
        let mut saved = read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        for missing in [false, true] {
            if missing {
                saved.libraries.push(SettingsLibrary {
                    reload_after_settings: true,
                    name: "Atlas".into(),
                    file: Some(dir.path().join("Atlas.bib").display().to_string()),
                    missing,
                    status: "Missing".into(),
                    fix: Some(SettingsFix {
                        id: PickerFix::LocateLibrary,
                        label: "Locate".into(),
                    }),
                });
            }
            let page = super::library(&saved, &BetterBibtex::default(), || false);
            let status = &page.groups[0].rows[0];
            assert!(status.controls.is_empty());
            if missing {
                assert_eq!(status.value.as_deref(), Some("Missing"));
            }
        }
    }

    fn link(row: &super::Row) -> Option<&str> {
        row.controls.iter().find_map(|control| match control {
            Control::Button {
                action: Effect::OpenLink { url },
                ..
            } => Some(url.as_str()),
            _ => None,
        })
    }

    #[test]
    fn the_row_follows_better_bibtex_from_missing_to_keeping_files() {
        let missing = auto_export(&BetterBibtex::default());
        assert_eq!(missing.value.as_deref(), Some("Better BibTeX isn’t installed"));
        assert_eq!(
            link(&missing),
            Some("https://retorque.re/zotero-better-bibtex/installation/")
        );

        let installed = BetterBibtex {
            installed: true,
            exports: vec![],
            recursive: vec![],
        };
        let none = auto_export(&installed);
        assert_eq!(none.value.as_deref(), Some("No automatic export yet"));
        assert!(none.help.as_deref().is_some_and(|help| help.contains("Keep updated")));
        assert_eq!(
            link(&none),
            Some("https://retorque.re/zotero-better-bibtex/exporting/auto/")
        );

        // An export proves the plugin even where its file was not found.
        let keeping = BetterBibtex {
            installed: false,
            exports: vec!["/invented/thesis.bib".into(), "/invented/研究.bib".into()],
            recursive: vec![],
        };
        let on = auto_export(&keeping);
        assert_eq!(on.value.as_deref(), Some("Better BibTeX keeps it current"));
        let help = on.help.unwrap_or_default();
        assert!(help.contains("thesis.bib") && help.contains("研究.bib"), "{help}");
        assert!(!help.contains("/invented"), "only file names: {help}");
        assert!(on.controls.is_empty());
    }

    #[test]
    fn a_library_is_kept_when_an_export_names_the_same_file() {
        let folder = tempfile::tempdir().unwrap();
        let kept_file = folder.path().join("kept.bib");
        let other = folder.path().join("other.bib");
        std::fs::write(&kept_file, "").unwrap();
        std::fs::write(&other, "").unwrap();
        std::fs::create_dir(folder.path().join("sub")).unwrap();
        let found = BetterBibtex {
            installed: true,
            exports: vec![folder.path().join("sub/../kept.bib"), folder.path().join("gone.bib")],
            recursive: vec![],
        };
        assert!(kept(&found, &kept_file));
        assert!(!kept(&found, &other));
        assert!(!kept(&found, &folder.path().join("gone.bib")));
        // A recursive export also writes its collections' files beside its own.
        let recursive = BetterBibtex {
            recursive: vec![ibis_sources::zotero_source::discovery::RecursiveExport {
                path: folder.path().join("sub/../kept.bib"),
                below: false,
            }],
            ..found
        };
        assert!(kept(&recursive, &other));
    }
}

#[cfg(test)]
mod online_services_tests {
    use crate::settings::Owner;
    use crate::settings::native::change_settings;
    use ibis_core::contract::settings::{
        Preference, PreferenceValue, SettingsChangeRequest, SettingsDetailControl as Control,
    };

    #[test]
    fn university_library_buttons_apply_the_displayed_choice_and_allow_changing_it() {
        use ibis_core::contract::settings::SettingsDetailAction;
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let submit = |request| change_settings(request, &owner, None, |_, _| unreachable!()).unwrap();
        let panel = || super::university_group(&owner.read().cites().unwrap().device);
        let press = |index: usize| {
            let group = panel();
            let Control::Button {
                action: SettingsDetailAction::Change { request, .. },
                ..
            } = &group.rows[0].controls[index]
            else {
                panic!("missing choice")
            };
            submit(request.clone());
        };
        assert!(matches!(panel().rows.last().unwrap().controls[0], Control::Text { .. }));
        submit(SettingsChangeRequest::Enter {
            entry: super::SettingsEntry::UniversityDomain {},
            text: Some("lantern.example".into()),
        });
        assert!(panel().rows[0].label.contains("Lantern University"));
        assert_eq!(panel().rows[0].controls.len(), 2);
        press(0);
        assert_eq!(panel().rows[0].controls.len(), 1);
        press(0);
        assert_eq!(panel().rows[0].id, "university-off");
        press(0);
        assert_eq!(panel().rows[0].controls.len(), 2);
    }

    #[test]
    fn service_switches_are_dimmed_while_online_actions_is_off() {
        crate::resting::wake();
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let set = |on| {
            change_settings(
                SettingsChangeRequest::Set {
                    key: Preference::OnlineActions,
                    value: PreferenceValue::Switch(on),
                },
                &owner,
                None,
                |_, _| Ok(0),
            )
            .unwrap()
        };
        let engine = crate::Engine::new()
            .unwrap()
            .with_online_settings(owner.path().to_owned());
        let usable = |on| {
            let page = super::online_services(&set(on), &engine);
            let accounts = page
                .groups
                .last()
                .unwrap()
                .rows
                .iter()
                .flat_map(|row| &row.controls)
                .filter_map(|control| {
                    if let Control::Text {
                        entry: super::SettingsEntry::Account { account },
                        typed: super::SettingsTextKind::Secret,
                        ..
                    } = control
                    {
                        Some(account.as_str())
                    } else {
                        None
                    }
                });
            let offered = crate::service::accounts::offered().filter(|account| !account.quiet);
            assert!(accounts.eq(offered.map(|account| account.name)));
            let rows = &page.groups[0].rows;
            let lab = rows.iter().find(|row| row.id == "lab").unwrap();
            assert!(lab.value.is_some());
            assert!(matches!(
                lab.controls.as_slice(),
                [Control::Toggle {
                    on: false,
                    action: None
                }]
            ));
            rows.iter()
                .filter(|row| row.id != "lab")
                .flat_map(|row| &row.controls)
                .all(|control| matches!(control, Control::Toggle { action: Some(_), .. }))
        };
        assert!(!usable(false));
        assert!(usable(true));
    }
}

#[test]
fn ai_access_reports_current_state_and_offers_the_opposite_action() {
    let directory = tempfile::tempdir().unwrap();
    let owner = super::Owner::open(directory.path().join("settings.json"));
    let engine = crate::Engine::new().unwrap();
    for paused in [false, true] {
        let saved = super::native::change_settings(Change::PauseAi { paused }, &owner, None, |_, _| Ok(0)).unwrap();
        let page = read(
            SettingsDetailRequest {
                target: Target::PauseAi {},
                query: None,
            },
            &saved,
            &[],
            &engine,
            || unreachable!(),
        )
        .unwrap();
        let row = &page.groups[0].rows[0];
        assert_eq!(row.value.as_deref(), Some(if paused { "Paused" } else { "On" }));
        assert!(matches!(&row.controls[..], [Control::Button {
            action: Effect::Change { request: Change::PauseAi { paused: next }, .. }, ..
        }] if *next != paused));
    }
}

fn local_switch(id: &str, setting: &super::device::Setting, on: bool, help: &str) -> Row {
    Row::new(id, crate::catalogue::say(None, setting.label, &[]))
        .help(crate::catalogue::say(None, help, &[]))
        .key(setting.key)
        .toggle(on, Some(change(setting.toggle(!on))))
}
