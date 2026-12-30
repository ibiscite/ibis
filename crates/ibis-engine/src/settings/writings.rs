//! Optional named writing contexts, directly editable in settings.json.
use super::{Settings, SettingsError};
use crate::chosen::Chosen;
use ibis_core::contract::OutputSpec;
use ibis_os::sync::MutexExt;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;

pub const MAX_WRITINGS: usize = 64;
pub const MAX_NAME: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Writing {
    pub name: String,
    #[serde(with = "format")]
    #[schemars(with = "format::Value")]
    pub format: OutputSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bibliography: Option<PathBuf>,
    /// Whether `bibliography` is the real file, with the links to it already
    /// followed. A path written by hand or by an older Ibis is followed once.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub followed: bool,
    /// Whether Ibis adds references to `bibliography`: the ones cited, and
    /// the ones an AI app proposes and the person confirms.
    #[serde(default = "yes", skip_serializing_if = "Clone::clone")]
    pub append_to_bibliography: bool,
}

fn yes() -> bool {
    true
}

impl Writing {
    pub fn appends(&self) -> bool {
        self.bibliography.is_some() && self.append_to_bibliography
    }
}

mod format {
    use super::*;
    use serde::{Deserializer, Serializer};
    #[derive(Deserialize, schemars::JsonSchema)]
    #[serde(untagged)]
    pub(super) enum Value {
        Name(String),
        Spec(OutputSpec),
    }
    pub fn serialize<S: Serializer>(value: &OutputSpec, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(output) = crate::outputs::named(value) {
            output.id.serialize(serializer)
        } else {
            value.serialize(serializer)
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<OutputSpec, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::Spec(spec) => Ok(spec),
            Value::Name(name) => crate::outputs::find(&name)
                .map(|output| output.output.clone())
                .or_else(|| crate::settings::custom_styles::valid(&name).then_some(OutputSpec::Csl { style: name }))
                .ok_or_else(|| serde::de::Error::custom("unknown writing format")),
        }
    }
}
#[derive(Debug, Error)]
pub enum WritingError {
    #[error("Give the project a name of 1 to 80 characters, without control characters.")]
    InvalidName,
    #[error("A project already has that name. Choose another name.")]
    DuplicateName,
    #[error("That project is no longer available. Choose a project again.")]
    NotFound,
    #[error("Ibis can remember at most 64 projects. Remove one before adding another.")]
    TooMany,
    #[error("The project definitions are not valid.")]
    Invalid,
    #[error("The document context could not be read.")]
    ContextUnavailable,
    #[error("The document context must name one bibliography and CSL style as plain values.")]
    InvalidContext,
    #[error("More than one project matches this context. Choose a project by name.")]
    AmbiguousContext,
    #[error("The project could not be saved. Try again.")]
    Settings(#[from] SettingsError),
}
fn name_key(name: &str) -> String {
    name.nfkc().flat_map(char::to_lowercase).collect()
}
pub fn validate(writings: &[Writing]) -> Result<(), WritingError> {
    if writings.len() > MAX_WRITINGS {
        return Err(WritingError::TooMany);
    }
    let mut names = std::collections::BTreeSet::new();
    for writing in writings {
        if writing.name.is_empty()
            || writing.name.trim() != writing.name
            || writing.name.chars().count() > MAX_NAME
            || writing
                .name
                .chars()
                .any(|c| c.is_control() || ibis_core::model::is_hidden(c))
        {
            return Err(WritingError::InvalidName);
        }
        if !names.insert(name_key(&writing.name)) {
            return Err(WritingError::DuplicateName);
        }
        if writing.bibliography.as_ref().is_some_and(|path| {
            !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
        }) {
            return Err(WritingError::Invalid);
        }
        let format = crate::outputs::resolve(&writing.format).map_err(|_| WritingError::Invalid)?;
        match &format {
            OutputSpec::Csl { style } | OutputSpec::Preset { name: style } | OutputSpec::Template { name: style }
                if style.is_empty() || style.len() > 256 || style.chars().any(char::is_control) =>
            {
                return Err(WritingError::Invalid);
            }
            OutputSpec::Key {
                command: Some(command), ..
            } if command.is_empty() || command.len() > 128 || command.chars().any(char::is_control) => {
                return Err(WritingError::Invalid);
            }
            // A project stays readable when its style file is on another computer.
            OutputSpec::Csl { style } if !crate::settings::custom_styles::valid(style) => {
                crate::settings::custom_styles::resolve(style, None).map_err(|_| WritingError::Invalid)?;
            }
            OutputSpec::Key { .. } => {
                ibis_core::syntax::capabilities(&format).map_err(|_| WritingError::Invalid)?;
            }
            _ => {}
        }
    }
    Ok(())
}
/// The names of the projects that take references, in their saved order.
pub fn taking(settings: &Settings) -> Vec<String> {
    let taking = settings.device.writings.iter().filter(|writing| writing.appends());
    taking.map(|writing| writing.name.clone()).collect()
}

pub fn find<'a>(settings: &'a Settings, name: &str) -> Result<&'a Writing, WritingError> {
    settings
        .device
        .writings
        .iter()
        .find(|writing| writing.name == name)
        .ok_or(WritingError::NotFound)
}
/// The real place of the `.bib` the person chose. It is kept as that place, so
/// a link pointed elsewhere later takes neither the project nor its
/// permission along.
fn chosen(bibliography: Option<PathBuf>) -> Result<Option<PathBuf>, WritingError> {
    bibliography
        .map(|path| Chosen::file(&path).map(PathBuf::from))
        .transpose()
        .map_err(|_| WritingError::Invalid)
}

/// The real places of saved files that were never followed, as this process
/// found them, or that one was away. A share that does not answer holds up
/// one read of the settings, not every one.
static FOUND: Mutex<BTreeMap<PathBuf, Option<PathBuf>>> = Mutex::new(BTreeMap::new());

/// Follow the links of every saved place that was never followed, as the
/// person chose it. Without `look`, only what is already known counts.
pub(super) fn follow(settings: &mut Settings, look: bool) -> bool {
    let mut changed = false;
    for writing in &mut settings.device.writings {
        #[cfg(windows)]
        if let Some(file) = &mut writing.bibliography {
            *file = ibis_sources::disk_path(file);
        }
        if writing.followed {
            continue;
        }
        let Some(path) = &writing.bibliography else { continue };
        let known = FOUND.recover_lock().get(path).cloned();
        let real = match known {
            None if look => self::look(path),
            known => known.flatten(),
        };
        if real.is_some() {
            (writing.bibliography, writing.followed, changed) = (real, true, true);
        }
    }
    changed
}

/// The real place of `path`, when this process found it.
pub(super) fn known(path: &Path) -> Option<PathBuf> {
    FOUND.recover_lock().get(path).cloned().flatten()
}

/// Ask the disk for the real place of `path`: None while it is away.
pub(super) fn look(path: &Path) -> Option<PathBuf> {
    let there = |real: PathBuf| {
        let file = real.clone();
        let there = ibis_sources::inspect_io(move || {
            ibis_os::atomic_file::slow_disk(&file);
            file.is_file()
        });
        (there == Some(true)).then_some(real)
    };
    let real = Chosen::file(path).ok().map(PathBuf::from).and_then(there);
    FOUND.recover_lock().insert(path.to_path_buf(), real.clone());
    real
}

pub fn create(
    settings: &mut Settings,
    name: String,
    format: OutputSpec,
    bibliography: Option<PathBuf>,
) -> Result<Writing, WritingError> {
    let bibliography = chosen(bibliography)?;
    let writing = Writing {
        name,
        format,
        followed: bibliography.is_some(),
        bibliography,
        append_to_bibliography: true,
    };
    let mut proposed = settings.device.writings.clone();
    proposed.push(writing.clone());
    validate(&proposed)?;
    settings.device.writings = proposed;
    Ok(writing)
}
pub fn rename(settings: &mut Settings, name: &str, new_name: String) -> Result<Writing, WritingError> {
    let mut proposed = settings.device.writings.clone();
    let writing = proposed
        .iter_mut()
        .find(|writing| writing.name == name)
        .ok_or(WritingError::NotFound)?;
    writing.name = new_name.clone();
    let renamed = writing.clone();
    validate(&proposed)?;
    settings.device.writings = proposed;
    for selected in settings
        .device
        .writing_apps
        .values_mut()
        .filter(|selected| selected.as_str() == name)
    {
        *selected = new_name.clone();
    }
    Ok(renamed)
}
/// What a change does to a project's `.bib`.
pub enum Bibliography {
    Keep,
    Clear,
    /// The person chose this file now. Only this follows a link.
    Choose(PathBuf),
}

impl Bibliography {
    pub fn given(path: Option<PathBuf>, clear: bool) -> Self {
        match path {
            _ if clear => Self::Clear,
            Some(path) => Self::Choose(path),
            None => Self::Keep,
        }
    }
}

pub fn update(
    settings: &mut Settings,
    name: &str,
    format: OutputSpec,
    bibliography: Bibliography,
    append: Option<bool>,
) -> Result<Writing, WritingError> {
    let mut proposed = settings.device.writings.clone();
    let writing = proposed
        .iter_mut()
        .find(|writing| writing.name == name)
        .ok_or(WritingError::NotFound)?;
    let place = match bibliography {
        Bibliography::Keep => None,
        Bibliography::Clear => Some(None),
        Bibliography::Choose(path) => Some(chosen(Some(path))?),
    };
    writing.format = format;
    if let Some(place) = place {
        writing.followed = place.is_some();
        writing.bibliography = place;
    }
    writing.append_to_bibliography = append.unwrap_or(writing.append_to_bibliography);
    let updated = writing.clone();
    validate(&proposed)?;
    settings.device.writings = proposed;
    Ok(updated)
}

pub(super) fn set_append(settings: &mut Settings, name: &str, enabled: bool) -> Result<(), WritingError> {
    let project = settings
        .device
        .writings
        .iter_mut()
        .find(|project| project.name == name)
        .ok_or(WritingError::NotFound)?;
    if enabled && project.bibliography.is_none() {
        return Err(WritingError::Invalid);
    }
    if enabled && !project.followed {
        project.bibliography = chosen(project.bibliography.take())?;
        project.followed = true;
    }
    project.append_to_bibliography = enabled;
    Ok(())
}
pub fn remove(settings: &mut Settings, name: &str) -> Result<Writing, WritingError> {
    let writing = find(settings, name)?.clone();
    settings.device.writings.retain(|writing| writing.name != name);
    settings.device.writing_apps.retain(|_, selected| selected != name);
    Ok(writing)
}
/// Select only from an editor/CLI's explicit context. A document name, sibling
/// bibliography, window title or URL never selects a writing. Only front matter
/// explicitly naming a bibliography or CSL style can do that.
pub fn from_context(
    settings: &Settings,
    document: Option<&Path>,
    bibliography: Option<&Path>,
    csl: Option<&str>,
) -> Result<Option<Writing>, WritingError> {
    let mut bibliography = bibliography.map(Path::to_path_buf);
    let mut csl = csl.map(str::to_owned);
    if let Some(document) = document {
        if document.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
            bibliography.get_or_insert_with(|| document.to_path_buf());
        } else if document.extension().is_some_and(|ext| {
            ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("qmd") || ext.eq_ignore_ascii_case("markdown")
        }) {
            let text = super::read_regular(document).map_err(|_| WritingError::ContextUnavailable)?;
            let mut lines = text.lines();
            if lines.next().is_some_and(|line| line.trim() == "---") {
                let mut closed = false;
                let mut seen = std::collections::BTreeSet::new();
                for line in lines {
                    if matches!(line.trim(), "---" | "...") {
                        closed = true;
                        break;
                    }
                    if line.starts_with(char::is_whitespace) {
                        continue;
                    }
                    let Some((key, value)) = line.split_once(':') else {
                        continue;
                    };
                    if !matches!(key, "bibliography" | "csl") {
                        continue;
                    }
                    if !seen.insert(key) {
                        return Err(WritingError::InvalidContext);
                    }
                    let value = scalar(value)?;
                    match key {
                        "bibliography" if bibliography.is_none() => {
                            let path = PathBuf::from(value);
                            bibliography = Some(if path.is_absolute() {
                                path
                            } else {
                                document.parent().unwrap_or(Path::new(".")).join(path)
                            });
                        }
                        "csl" if csl.is_none() => csl = Some(value),
                        _ => {}
                    }
                }
                if !closed {
                    return Err(WritingError::InvalidContext);
                }
            }
        }
    }
    if bibliography.is_none() && csl.is_none() {
        return Ok(None);
    }
    let matches: Vec<_> = settings
        .device
        .writings
        .iter()
        .filter(|writing| {
            bibliography.as_ref().is_none_or(|path| {
                writing
                    .bibliography
                    .as_ref()
                    .is_some_and(|saved| same_path(saved, path))
            }) && csl
                .as_ref()
                .is_none_or(|style| match crate::outputs::resolve(&writing.format) {
                    Ok(OutputSpec::Csl { style: saved }) => style_id(style) == saved,
                    _ => false,
                })
        })
        .collect();
    match matches.as_slice() {
        [] => Ok(None),
        [writing] => Ok(Some((*writing).clone())),
        _ => Err(WritingError::AmbiguousContext),
    }
}
fn style_id(style: &str) -> &str {
    style.strip_suffix(".csl").unwrap_or(style)
}
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    fn normalized(path: &Path) -> PathBuf {
        if let Ok(path) = ibis_sources::real_path(path) {
            return path;
        }
        let mut result = PathBuf::new();
        for component in path.components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    result.pop();
                }
                component => result.push(component.as_os_str()),
            }
        }
        result
    }
    normalized(a) == normalized(b)
}
fn scalar(value: &str) -> Result<String, WritingError> {
    let value = value.trim();
    if value.starts_with('"') {
        return serde_json::from_str(value).map_err(|_| WritingError::InvalidContext);
    }
    if value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2 {
        return Ok(value[1..value.len() - 1].replace("''", "'"));
    }
    if value.is_empty() || value.starts_with(['[', '{', '&', '*', '|', '>']) || value.contains(" #") {
        return Err(WritingError::InvalidContext);
    }
    Ok(value.to_owned())
}

use ibis_core::contract::{Problem, Recovery, RecoveryInfo};

impl From<&crate::settings::writings::WritingError> for Problem {
    fn from(error: &crate::settings::writings::WritingError) -> Self {
        use crate::settings::writings::WritingError as P;
        let (code, recovery) = match error {
            P::InvalidName => ("invalid-name", Recovery::RenameProject),
            P::DuplicateName => ("duplicate-name", Recovery::RenameProject),
            P::NotFound => ("not-found", Recovery::ChooseProject),
            P::TooMany => ("too-many", Recovery::RemoveProject),
            P::Invalid => ("invalid", Recovery::ReviewSettings),
            P::ContextUnavailable => ("context-unavailable", Recovery::Retry),
            P::InvalidContext => ("invalid-context", Recovery::EditInput),
            P::AmbiguousContext => ("ambiguous-context", Recovery::ChooseProject),
            P::Settings(error) => return error.into(),
        };
        Self {
            code: format!("project-{code}"),
            info: RecoveryInfo::new(&format!("app-project-error-{code}"), recovery),
        }
    }
}
