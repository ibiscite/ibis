//! The review and its choices are shared by every shell.
use super::super::manuscript;
use super::*;
use crate::request::MergeChoice;

struct BadChoice {
    choice: String,
    key: Option<String>,
    also_take: Option<String>,
}

impl From<String> for BadChoice {
    fn from(choice: String) -> Self {
        Self {
            choice,
            key: None,
            also_take: None,
        }
    }
}

/// Resolve every choice before making one edit. Two offers for one field
/// must agree, since KEY:FIELD cannot say which of them the person meant.
fn take_fields(
    file: &BibFile<'_>,
    differences: &[tools::Difference],
    take: &BTreeSet<String>,
) -> Result<String, BadChoice> {
    let mut edits = FieldEdits::new();
    let mut dates = BTreeMap::new();
    let crlf = file.text().contains("\r\n");
    for offer in differences {
        let choice = format!("{}:{}", offer.key, offer.field);
        let Some(choice) = take.get(&choice) else { continue };
        let index = offer.index;
        let entry = &file.entries()[index];
        if matches!(offer.field.as_str(), "year" | "month" | "day") {
            let previous = if entry.has("date") { offer.ours.as_deref() } else { None };
            dates.insert(index, (previous, choice));
        }
        let fields = edits.entry(index).or_default();
        if !fields.iter().any(|(name, _)| *name == offer.field) {
            let mut value = offer.theirs.replace("\r\n", "\n");
            if crlf {
                value = value.replace('\n', "\r\n");
            }
            let value = if offer.field == "month" {
                entry.month_value(&value)
            } else {
                format!("{{{value}}}")
            };
            fields.push((&offer.field, Some(value)));
        }
    }
    let mut replaced = Vec::new();
    for (index, changes) in edits {
        let entry = &file.entries()[index];
        let date = dates.get(&index);
        if let Some((_, choice)) = date
            && changes.iter().any(|(field, _)| *field == "date")
        {
            return Err((*choice).clone().into());
        }
        let text = entry
            .merged_text(&changes, date.and_then(|(value, _)| *value))
            .map_err(|_| date.map_or_else(|| entry.key.clone(), |(_, choice)| (*choice).clone()))?;
        replaced.push((index, text));
    }
    let text = file.with_entries(&replaced);
    if let Some((_, choice)) = dates.values().next() {
        let after = BibFile::read(&text).map_err(|_| (*choice).clone())?;
        if let Some(index) = tools::invalid_day(&after, dates.keys().copied()).map_err(|_| (*choice).clone())? {
            let key = &file.entries()[index].key;
            let needed = ["day", "month", "year"]
                .into_iter()
                .find(|&field| {
                    differences
                        .iter()
                        .any(|d| d.key == *key && d.field == field && d.resolved)
                        && !take.iter().any(|c| c.eq_ignore_ascii_case(&format!("{key}:{field}")))
                })
                .map(|field| format!("{key}:{field}"));
            return Err(BadChoice {
                choice: dates[&index].1.clone(),
                key: None,
                also_take: needed,
            });
        }
    }
    Ok(text)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MergeReview {
    /// Stable across selections, different for every input path or byte change.
    pub revision: Fingerprint,
    pub can_apply: bool,
    pub lines: Vec<MergeLine>,
    pub only_yours: Vec<OnlyYours>,
    pub formatting_only: usize,
    pub formatting_label: String,
    pub notes: Vec<String>,
    /// Notes drawn separately in a window, by their place in the command's
    /// output. Never identify one by comparing translated text.
    #[serde(skip)]
    pub(crate) separate_notes: BTreeMap<usize, ReviewNote>,
    #[serde(skip)]
    pub(crate) linked: BTreeSet<usize>,
    #[serde(skip)]
    pub(crate) needs: BTreeMap<usize, Vec<usize>>,
    #[serde(skip)]
    pub(crate) dependants: BTreeMap<usize, Vec<usize>>,
    #[serde(skip)]
    pub(crate) definitions_only: bool,
    pub suggest_documents: bool,
    pub text: Option<TextChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OnlyYours {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewNote {
    /// Index into BibChange.renamed.
    Clash(usize),
    SeparateUndos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LineKind {
    New,
    Added,
    Different,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MergeLine {
    #[serde(skip)]
    pub(crate) window_label: String,
    pub id: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub occurrences: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
    pub choice: String,
    pub kind: LineKind,
    pub key: String,
    pub other_key: String,
    pub field: Option<String>,
    pub ours: Option<String>,
    pub theirs: String,
    pub label: String,
    pub available: bool,
    pub default_taken: bool,
    pub taken: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TextChange {
    pub label: String,
    pub default_taken: bool,
    pub taken: bool,
    pub count: usize,
    pub lines: Vec<TextLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TextLine {
    pub file: String,
    pub line: usize,
    pub before: String,
    pub after: String,
}

pub(super) fn words(id: &str, args: &[(&str, &str)]) -> String {
    crate::catalogue::text(id, None, args).unwrap_or_default()
}

pub(super) fn field_name(field: &str) -> String {
    let id = match field {
        "volume" => "locator-volume",
        "pages" => "preview-pages",
        "title" => "intent-title",
        "author" => "home-local-author",
        "year" => "intent-year",
        "month" => "bib-merge-month",
        "day" => "bib-merge-day",
        "date" => "record-date",
        "journal" | "journaltitle" => "bib-merge-journal",
        "publisher" => "record-publisher",
        "editor" => "record-editor",
        "edition" => "bib-merge-edition",
        "issue" | "number" => "locator-issue",
        "note" => "locator-note",
        "abstract" => "record-abstract",
        "isbn" => "record-isbn",
        "doi" => "settings-doi-field",
        "url" => "record-url",
        "ids" => "bib-merge-aliases",
        "file" | "local-url" => "home-merge-linked-file",
        _ => return field.to_owned(),
    };
    words(id, &[])
}

pub(super) fn with_inputs(token: Fingerprint, inputs: &[(PathBuf, Fingerprint)]) -> Fingerprint {
    inputs.iter().fold(token, |token, (input, revision)| {
        bib::token(input, token.as_str(), revision.as_str())
    })
}

fn alias_conflict(file: &BibFile<'_>, d: &tools::Difference) -> Option<String> {
    if d.field != "ids" {
        return None;
    }
    let aliases = |v: &str| {
        v.split(',')
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
    };
    let old = aliases(d.ours.as_deref().unwrap_or_default());
    let new = aliases(&d.theirs);
    // No merge can retire a key already used in the person's text.
    old.difference(&new)
        .next()
        .or_else(|| new.difference(&old).find(|alias| !file.key_unused(alias)))
        .cloned()
}

#[derive(Default)]
struct Choices {
    take: BTreeSet<String>,
    leave: BTreeSet<String>,
    omitted: BTreeSet<String>,
}

fn choices(
    file: &BibFile<'_>,
    merged: &tools::Merged,
    take: &[MergeChoice],
    leave: &[MergeChoice],
) -> Result<Choices, BadChoice> {
    if take.is_empty() && leave.is_empty() {
        return Ok(Choices::default());
    }
    let count = merged.added.len();
    let mut names = BTreeSet::new();
    let mut ids = BTreeMap::new();
    for (i, entry) in merged.added.iter().enumerate() {
        names.insert((true, entry.key.clone()));
        ids.insert(i + 1, (true, entry.key.clone()));
    }
    for (i, d) in merged.differences.iter().enumerate() {
        let key = (false, format!("{}:{}", d.key, d.field));
        names.insert(key.clone());
        ids.insert(count + i + 1, key);
    }
    let resolve = |input: &MergeChoice| -> Result<(bool, String), BadChoice> {
        let choice = match input {
            MergeChoice::Id(id) => return ids.get(id).cloned().ok_or_else(|| BadChoice::from(id.to_string())),
            MergeChoice::Name(choice) => choice,
        };
        let entry = (true, choice.clone());
        let field = choice
            .rsplit_once(':')
            .map(|(key, field)| (false, format!("{key}:{}", field.to_ascii_lowercase())))
            .filter(|name| names.contains(name));
        match (names.contains(&entry), field) {
            (true, None) => Ok(entry),
            (false, Some(field)) => Ok(field),
            _ => Err(BadChoice {
                choice: choice.clone(),
                key: choice
                    .rsplit_once(':')
                    .and_then(|(key, _)| matches!(file.entry(key), Err(EditProblem::Repeated)).then(|| key.into())),
                also_take: None,
            }),
        }
    };
    let chosen = take.iter().map(resolve).collect::<Result<BTreeSet<_>, _>>()?;
    let mut result = Choices::default();
    for item in leave {
        let line = resolve(item)?;
        if chosen.contains(&line) {
            return Err(line.1.into());
        }
        if line.0 {
            result.omitted.insert(line.1);
        } else {
            result.leave.insert(line.1);
        }
    }
    result.take = chosen
        .into_iter()
        .filter_map(|(new, name)| (!new).then_some(name))
        .collect();
    Ok(result)
}

fn select(
    file: &BibFile<'_>,
    merged: &tools::Merged,
    choices: &Choices,
) -> Result<(Vec<MergeLine>, BTreeSet<String>), BadChoice> {
    let mut lines = Vec::new();
    let mut offered = BTreeMap::new();
    for d in &merged.differences {
        let id = format!("{}:{}", d.key, d.field);
        let (value, clear) = offered.entry(id).or_insert((&d.theirs, true));
        *clear &= d.resolved && *value == &d.theirs;
    }
    let Choices { take, leave, omitted } = choices;
    let mut selected = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for (i, d) in merged.differences.iter().enumerate() {
        let choice = format!("{}:{}", d.key, d.field);
        if !seen.insert((choice.clone(), &d.theirs)) {
            continue;
        }
        let conflict = alias_conflict(file, d);
        let available = offered[&choice].1 && conflict.is_none() && d.repeated.is_none();
        if !available && take.contains(&choice) {
            return Err(BadChoice {
                choice,
                key: conflict,
                also_take: None,
            });
        }
        let (kind, id) = if d.ours.is_some() {
            (LineKind::Different, "bib-merge-different")
        } else {
            (LineKind::Added, "bib-merge-added")
        };
        let effects: Vec<_> = d
            .effects
            .iter()
            .map(|effect| {
                words(
                    "bib-merge-effect",
                    &[
                        ("key", &effect.key),
                        ("field", &field_name(&effect.field)),
                        ("before", &effect.before),
                        ("after", &effect.after),
                    ],
                )
            })
            .collect();
        let default_taken = available && kind == LineKind::Added && effects.is_empty();
        let taken = take.contains(&choice) || default_taken && !leave.contains(&choice);
        if taken {
            selected.insert(choice.clone());
        }
        let other = if d.key != d.other_key {
            words("bib-merge-their-key", &[("key", &d.other_key)])
        } else {
            String::new()
        };
        let label = words(
            id,
            &[
                ("by", &d.by),
                ("field", &field_name(&d.field)),
                ("ours", d.ours.as_deref().unwrap_or_default()),
                ("theirs", &d.theirs),
                ("other", &other),
            ],
        );
        let label = if let Some((field, values)) = &d.repeated {
            words(
                "bib-merge-repeated-field",
                &[
                    ("by", &d.by),
                    ("field", &field_name(field)),
                    ("values", &values.join(", ")),
                    ("theirs", &d.theirs),
                ],
            )
        } else if !available {
            words("bib-merge-unavailable", &[("label", &label)])
        } else if !effects.is_empty() {
            words(
                "bib-merge-effects",
                &[("label", &label), ("effects", &effects.join(", "))],
            )
        } else {
            label
        };
        lines.push(MergeLine {
            window_label: String::new(),
            id: merged.added.len() + i + 1,
            occurrences: d
                .repeated
                .as_ref()
                .map(|(_, values)| values.clone())
                .unwrap_or_default(),
            effects,
            choice,
            kind,
            key: d.key.clone(),
            other_key: d.other_key.clone(),
            field: Some(d.field.clone()),
            ours: d.ours.clone(),
            theirs: d.theirs.clone(),
            available,
            default_taken,
            taken,
            label,
        });
    }
    for (i, entry) in merged.added.iter().enumerate() {
        let title = if entry.title.is_empty() {
            &entry.other_key
        } else {
            &entry.title
        };
        let mut label = words("bib-merge-new", &[("by", &entry.by), ("title", title)]);
        let mut effects = Vec::new();
        if !entry.omitted_files.is_empty() {
            let warning = words("bib-merge-left-out-file", &[("files", &entry.omitted_files.join(", "))]);
            label.push(' ');
            label.push_str(&warning);
            effects.push(warning);
        }
        lines.push(MergeLine {
            window_label: String::new(),
            id: i + 1,
            occurrences: vec![],
            effects,
            choice: entry.key.clone(),
            kind: LineKind::New,
            key: entry.key.clone(),
            other_key: entry.other_key.clone(),
            field: None,
            ours: None,
            theirs: title.clone(),
            available: true,
            default_taken: true,
            taken: !omitted.contains(&entry.key),
            label,
        });
    }
    let mut counts = BTreeMap::new();
    for line in &lines {
        *counts.entry(line.label.as_str()).or_insert(0usize) += 1;
    }
    let repeated: Vec<_> = lines.iter().map(|line| counts[line.label.as_str()] > 1).collect();
    for (line, repeated) in lines.iter_mut().zip(repeated) {
        line.window_label = if repeated
            && line.field.is_some()
            && let Some(title) =
                super::title(&file.entries()[merged.differences[line.id - merged.added.len() - 1].index])
        {
            words(
                "home-merge-titled",
                &[("key", &line.key), ("title", &title), ("change", &line.label)],
            )
        } else {
            words("home-merge-key", &[("key", &line.key), ("change", &line.label)])
        };
    }
    Ok((lines, selected))
}

pub(super) fn plan(
    engine: &Engine,
    path: &Path,
    before: &str,
    request: &BibRequest,
    cancel: &Cancellation,
) -> Result<Result<Plan, BibResult>, EngineError> {
    let BibRequest::Merge {
        other,
        documents,
        take,
        leave,
        change_text,
        revision,
        ..
    } = request
    else {
        return Err(bad_input());
    };
    if revision.is_none() && take.iter().chain(leave).any(|c| matches!(c, MergeChoice::Id(_))) {
        return Ok(Err(refused(WriteProblem::Changed.into())));
    }
    let mut plan = Plan::default();
    let other = bib_path(other)?;
    let text = match bib::read(&other) {
        Ok(text) => text,
        Err(error) => return Ok(Err(refused(error))),
    };
    let other_text = readable(&other, &text, &mut plan.skipped);
    plan.inputs
        .push((other.clone(), Fingerprint::of_bytes(text.as_bytes())));
    let mut cited = BTreeMap::<String, Vec<String>>::new();
    let mut checked = BTreeSet::new();
    let mut places = Vec::new();
    for document in documents {
        let document = std::path::absolute(document).map_err(|_| bad_input())?;
        if !checked.insert(document.clone()) {
            continue;
        }
        let file = name(&document);
        let citations = engine.manuscript_citations(&document, cancel)?;
        plan.inputs.push((document, citations.fingerprint));
        for (key, line) in &citations.places {
            cited.entry(key.clone()).or_default().push(format!("{file}:{line}"));
        }
        places.push(citations.places);
    }
    let current = with_inputs(confirm(path, before, ""), &plan.inputs);
    if revision.as_ref().is_some_and(|given| *given != current) {
        return Ok(Err(refused(WriteProblem::Changed.into())));
    }
    let (Ok(into), Ok(theirs)) = (BibFile::read(before), BibFile::read(&other_text)) else {
        return Ok(Err(refused_in(before, WriteProblem::Damaged.into())));
    };
    let mut selection = Ok(Choices::default());
    let mut merged = match tools::merge(&into, &theirs, path.parent().zip(other.parent()), |merged| {
        selection = choices(&into, merged, take, leave);
        selection.as_ref().map(|c| c.omitted.clone()).unwrap_or_default()
    }) {
        Ok(merged) => merged,
        Err(tools::MergeProblem::Repeated(key)) => {
            let choice = take.iter().chain(leave).find_map(|c| match c {
                MergeChoice::Name(name) if name.rsplit_once(':').is_some_and(|(k, _)| k.eq_ignore_ascii_case(&key)) => {
                    Some(name)
                }
                _ => None,
            });
            return Ok(Err(BibResult::Refused {
                files: Vec::new(),
                pdfs: Vec::new(),
                refusal: WriteProblem::Repeated,
                key: Some(key),
                take: choice.cloned(),
                line: None,
                also_take: None,
                message: None,
                refreshed: None,
            }));
        }
        Err(tools::MergeProblem::Unreadable) => {
            let error = bib::check_links(&into)
                .err()
                .unwrap_or_else(|| WriteProblem::Damaged.into());
            return Ok(Err(refused_in(before, error)));
        }
        Err(tools::MergeProblem::StringConflict(_)) => return Ok(Err(refused(WriteProblem::StringConflict.into()))),
    };
    let Ok(file) = BibFile::read(&merged.text) else {
        return Ok(Err(refused(WriteProblem::Damaged.into())));
    };
    let bad = |error: BadChoice| BibResult::Refused {
        files: Vec::new(),
        pdfs: Vec::new(),
        message: merged
            .differences
            .iter()
            .find(|d| format!("{}:{}", d.key, d.field) == error.choice)
            .and_then(|d| d.repeated.as_ref().map(|(field, _)| (field, &d.key)))
            .map(|(field, key)| words("bib-merge-cant-repeat", &[("field", &field_name(field)), ("key", key)])),
        refusal: WriteProblem::Invalid,
        line: None,
        key: error.key,
        also_take: error.also_take,
        take: Some(error.choice),
        refreshed: None,
    };
    let choices = match selection {
        Ok(c) => c,
        Err(error) => return Ok(Err(bad(error))),
    };
    let (lines, selected) = match select(&file, &merged, &choices) {
        Ok(choices) => choices,
        Err(error) => return Ok(Err(bad(error))),
    };
    // Additions keep their one-based ids even when omitted. Connect both
    // directions so either end of a cycle can restore the entire group.
    let names: BTreeMap<_, _> = merged
        .added
        .iter()
        .enumerate()
        .flat_map(|(index, entry)| {
            std::iter::once(&entry.key)
                .chain(&entry.aliases)
                .map(move |key| (key.to_lowercase(), index + 1))
        })
        .collect();
    let mut needs = BTreeMap::<usize, Vec<usize>>::new();
    let mut dependants = BTreeMap::<usize, Vec<usize>>::new();
    for (key, targets) in &merged.needs {
        let Some(&id) = names.get(&key.to_lowercase()) else {
            continue;
        };
        for target in targets {
            if let Some(&other) = names.get(&target.to_lowercase()) {
                needs.entry(id).or_default().push(other);
                dependants.entry(other).or_default().push(id);
            }
        }
    }
    let linked = lines
        .iter()
        .filter(|line| !line.effects.is_empty() || merged.needs_plan(&line.key, line.field.as_deref()))
        .map(|line| line.id)
        .collect();
    let mut blocked = overlapping_citations(&merged, &cited);
    plan.after = if selected.is_empty() {
        std::mem::take(&mut merged.text)
    } else {
        match take_fields(&file, &merged.differences, &selected) {
            Ok(text) => text,
            Err(error) => return Ok(Err(bad(error))),
        }
    };
    match merged.protect_files(&mut plan.after, into.entries().len()) {
        Ok(Some(key)) => {
            let mut result = refused(WriteProblem::Invalid.into());
            if let BibResult::Refused { message, .. } = &mut result {
                *message = Some(words("bib-merge-changed-file", &[("key", &key)]));
            }
            return Ok(Err(result));
        }
        Err(_) => return Ok(Err(refused(WriteProblem::Damaged.into()))),
        Ok(None) => (),
    }
    let Ok(finished) = BibFile::read(&plan.after) else {
        return Ok(Err(refused(WriteProblem::Damaged.into())));
    };
    if !finished.retains_keys(&into) {
        return Ok(Err(refused(WriteProblem::Invalid.into())));
    }
    match tools::missing_link(&finished, into.entries().len(), &selected) {
        Ok(Some((choice, target))) => {
            let required = merged.added.iter().find(|entry| {
                choices.omitted.contains(&entry.key) && (entry.key == target || entry.aliases.contains(&target))
            });
            let (message, also_take) = if let Some(entry) = required {
                (
                    words("bib-merge-needs-link", &[("choice", &choice), ("target", &entry.key)]),
                    Some(entry.key.clone()),
                )
            } else {
                (
                    words("bib-merge-no-link", &[("choice", &choice), ("target", &target)]),
                    None,
                )
            };
            return Ok(Err(BibResult::Refused {
                files: Vec::new(),
                pdfs: Vec::new(),
                refusal: WriteProblem::Invalid,
                message: Some(message),
                take: Some(choice),
                also_take,
                refreshed: None,
                key: None,
                line: None,
            }));
        }
        Err(_) => return Ok(Err(refused(WriteProblem::Damaged.into()))),
        Ok(None) => (),
    }
    let mut review = MergeReview {
        revision: current,
        can_apply: plan.after != before,
        linked,
        needs,
        dependants,
        definitions_only: merged.definitions_only,
        lines,
        only_yours: merged
            .only_ours
            .into_iter()
            .map(|(key, by)| OnlyYours {
                key,
                label: words("bib-merge-only", &[("by", &by)]),
            })
            .collect(),
        formatting_only: merged.formatting_only,
        formatting_label: crate::catalogue::counted("bib-merge-formatting", &[], &[("count", merged.formatting_only)])
            .unwrap_or_default(),
        notes: Vec::new(),
        separate_notes: BTreeMap::new(),
        suggest_documents: false,
        text: None,
    };
    for finding in merged.unreadable_ours {
        let key = finding.key.as_deref().unwrap_or_default();
        let place = format!("{}:{}", name(path), finding.line.unwrap_or_default());
        let paper = words("cli-warning-syntax-entry", &[]);
        let args = [("key", key), ("paper", &paper), ("where", &place)];
        review.notes.push(words("home-merge-ours", &args));
    }
    for finding in merged.unreadable_theirs {
        let key = finding.key.as_deref().unwrap_or_default();
        let line = finding.line.unwrap_or_default().to_string();
        let skipped = words("cli-bib-skipped", &[("name", &name(&other)), ("line", &line)]);
        review
            .notes
            .push(words("home-merge-key", &[("key", key), ("change", &skipped)]));
    }
    for (choice, target) in merged.missing_links {
        review
            .notes
            .push(words("bib-merge-no-link", &[("choice", &choice), ("target", &target)]));
    }
    plan.separate = merged.separate;
    for keys in &plan.separate {
        review
            .notes
            .push(words("bib-merge-separate", &[("keys", &keys.join(", "))]));
    }
    let kept: BTreeSet<_> = review
        .lines
        .iter()
        .filter(|line| line.taken && line.field.as_deref() == Some("ids"))
        .flat_map(|line| {
            line.theirs
                .split(',')
                .map(move |alias| (line.key.as_str(), alias.trim()))
        })
        .collect();
    let mut replacements = BTreeMap::new();
    let mut their_keys = BTreeSet::new();
    let mut repeated = BTreeSet::new();
    for entry in theirs.entries() {
        if !their_keys.insert(&entry.key) {
            repeated.insert(&entry.key);
        }
    }
    let mut unsettled = false;
    for rename in merged.renamed {
        let key = rename.key;
        let new_key = rename.new_key;
        if choices.omitted.contains(&new_key) {
            if matches!(rename.reason, tools::RenameReason::Clash(..))
                && let Some(places) = cited.get(&key)
            {
                let message = words("bib-merge-left-out-citation", &[("key", &key), ("place", &places[0])]);
                // An overlap below must report every affected line, including
                // citations of the paper that would take this one's key.
                if *change_text && blocked.is_empty() {
                    return Ok(Err(BibResult::Refused {
                        refusal: WriteProblem::Invalid,
                        key: Some(key),
                        message: Some(message),
                        take: None,
                        also_take: None,
                        line: None,
                        refreshed: None,
                        files: vec![],
                        pdfs: vec![],
                    }));
                }
                review.notes.push(message);
                unsettled = true;
            }
            continue;
        }
        if kept.contains(&(new_key.as_str(), key.as_str())) {
            continue;
        }
        review.suggest_documents |= documents.is_empty() && !repeated.contains(&key);
        let mut cited_in = cited.remove(&key).unwrap_or_default();
        let citations = cited_in.len();
        cited_in.dedup();
        let mut clash = None;
        let mut referenced_by = None;
        match rename.reason {
            tools::RenameReason::Clash(one, two) => {
                let incoming = one.incoming;
                let id = if incoming {
                    "bib-merge-two-incoming"
                } else {
                    "bib-merge-clash"
                };
                let ours_at = format!("{}:{}", name(if incoming { &other } else { path }), one.line);
                let theirs_at = format!("{}:{}", name(&other), two.line);
                let ours = clash_label(one);
                let theirs = clash_label(two);
                if !incoming {
                    review
                        .separate_notes
                        .insert(review.notes.len(), ReviewNote::Clash(plan.renamed.len()));
                }
                review.notes.push(words(
                    id,
                    &[
                        ("key", &key),
                        ("new", &new_key),
                        ("ours", &ours),
                        ("theirs", &theirs),
                        ("first", &ours_at),
                        ("second", &theirs_at),
                    ],
                ));
                if documents.is_empty() && !incoming {
                    review.notes.push(words("bib-merge-still", &[("key", &key)]));
                }
                clash = Some(Clash {
                    ours,
                    theirs,
                    ours_at,
                    theirs_at,
                });
            }
            tools::RenameReason::MissingTarget(entry) => {
                review.notes.push(words(
                    "bib-merge-missing-target",
                    &[("entry", &entry), ("key", &key), ("new", &new_key)],
                ));
                referenced_by = Some(entry);
            }
            tools::RenameReason::Reserved => review
                .notes
                .push(words("bib-merge-rename", &[("key", &key), ("new", &new_key)])),
        }
        if !documents.is_empty() {
            review.notes.push(
                crate::catalogue::counted(
                    "bib-merge-citations",
                    &[("key", &key), ("places", &cited_in.join(", "))],
                    &[("count", citations)],
                )
                .unwrap_or_default(),
            );
        }
        if citations != 0 {
            replacements.insert(key.clone(), new_key.clone());
        }
        plan.renamed.push(RenamedKey {
            key,
            new_key,
            clash,
            referenced_by,
            cited_in,
            citations,
        });
    }
    let renamed: BTreeSet<_> = plan.renamed.iter().map(|rename| &rename.key).collect();
    for (key, existing) in merged.duplicates {
        if key == existing || choices.omitted.contains(&existing) || kept.contains(&(existing.as_str(), key.as_str())) {
            continue;
        }
        let mut cited_in = Vec::new();
        if !merged.retained_aliases.contains(&key) && !renamed.contains(&key) {
            review.suggest_documents |= documents.is_empty() && !repeated.contains(&key);
            review
                .notes
                .push(words("bib-merge-duplicate", &[("key", &key), ("existing", &existing)]));
            cited_in = cited.remove(&key).unwrap_or_default();
            if !cited_in.is_empty() {
                cited_in.dedup();
                review.notes.push(words(
                    "bib-merge-cited",
                    &[("documents", &cited_in.join(", ")), ("new", &existing)],
                ));
                replacements.insert(key.clone(), existing.clone());
            }
        }
        plan.duplicates.push(Duplicate {
            key,
            existing,
            cited_in,
        });
    }
    if let Some(key) = replacements.keys().find(|key| repeated.contains(*key)) {
        if *change_text {
            return Ok(Err(BibResult::Refused {
                files: Vec::new(),
                pdfs: Vec::new(),
                refusal: WriteProblem::Repeated,
                key: Some(key.clone()),
                take: None,
                message: None,
                refreshed: None,
                line: None,
                also_take: None,
            }));
        }
        review.notes.push(words("bib-merge-ambiguous", &[("key", key)]));
    } else {
        let preview = if blocked.is_empty() && !unsettled && !replacements.is_empty() {
            preview_text(&mut plan, &replacements, places, &mut blocked, *change_text, cancel)
        } else {
            Ok(None)
        };
        match preview {
            Ok(_) if !blocked.is_empty() => {
                let message = words("bib-merge-uneditable", &[("places", &blocked.join(", "))]);
                if *change_text {
                    return Ok(Err(BibResult::Refused {
                        files: Vec::new(),
                        pdfs: Vec::new(),
                        message: Some(message),
                        refusal: WriteProblem::Invalid,
                        refreshed: None,
                        key: None,
                        take: None,
                        also_take: None,
                        line: None,
                    }));
                }
                review.notes.push(message);
            }
            Ok(text) => {
                if text.is_some() {
                    review
                        .separate_notes
                        .insert(review.notes.len(), ReviewNote::SeparateUndos);
                    review.notes.push(words("bib-merge-undo-warning", &[]));
                }
                review.text = text;
            }
            Err(error) => return Ok(Err(refused(error))),
        }
    }
    review.can_apply |= !plan.texts.is_empty();
    plan.review = Some(review);
    Ok(Ok(plan))
}

// In x → y → z a retry cannot tell an original y from one written before a stop.
// Check both steps, even if only x is cited or the user leaves z out of this merge.
fn overlapping_citations(merged: &tools::Merged, cited: &BTreeMap<String, Vec<String>>) -> Vec<String> {
    if cited.is_empty() {
        return Vec::new();
    }
    let changes = merged.renamed.iter().map(|r| (&r.key, &r.new_key)).chain(
        merged
            .duplicates
            .iter()
            .filter(|(key, new)| key != new && !merged.retained_aliases.contains(key))
            .map(|(key, new)| (key, new)),
    );
    let (sources, destinations): (BTreeSet<_>, BTreeSet<_>) = changes.clone().unzip();
    changes
        .filter(|(key, new)| destinations.contains(key) || sources.contains(new))
        .filter_map(|(key, _)| cited.get(key))
        .flatten()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .cloned()
        .collect()
}

fn preview_text(
    plan: &mut Plan,
    replacements: &BTreeMap<String, String>,
    places: Vec<Vec<(String, usize)>>,
    blocked: &mut Vec<String>,
    taken: bool,
    cancel: &Cancellation,
) -> Result<Option<TextChange>, WriteError> {
    let mut change = TextChange {
        label: words("bib-merge-change-text", &[]),
        default_taken: false,
        taken,
        count: 0,
        lines: Vec::new(),
    };
    let destinations: BTreeSet<_> = BibFile::read(&plan.after)
        .map_err(bib::problem)?
        .entries()
        .iter()
        .map(|entry| entry.key.clone())
        .collect();
    if replacements.values().any(|key| !destinations.contains(key)) {
        return Err(WriteProblem::Changed.into());
    }
    for ((path, fingerprint), found) in plan.inputs.iter().skip(1).zip(places) {
        let mut needed = BTreeMap::<String, Vec<usize>>::new();
        for (key, line) in found {
            if replacements.contains_key(&key) {
                needed.entry(key).or_default().push(line);
            }
        }
        if needed.is_empty() {
            continue;
        }
        if ibis_core::contract::TextKind::of(path).is_none() {
            blocked.push(name(path));
            continue;
        }
        let before = bib::read(path)?;
        if Fingerprint::of_bytes(before.as_bytes()) != *fingerprint {
            return Err(WriteProblem::Changed.into());
        }
        let Some(keys) = manuscript::keys(path, &before, cancel) else {
            blocked.push(name(path));
            continue;
        };
        let mut editable = BTreeMap::<String, Vec<usize>>::new();
        let mut changes = Vec::new();
        let mut lines = Vec::new();
        for line in keys.lines() {
            let to = |key: &str| replacements.get(key).map(String::as_str);
            let Some(edit) = manuscript::renamed(&before, &keys, line, to) else {
                continue;
            };
            for (index, key) in keys.replaced(&edit) {
                changes.push((index, replacements[key].clone()));
                editable.entry(key.into()).or_default().push(line);
                change.count += 1;
            }
            lines.push((line, edit));
        }
        // A decoded Typst label, for example, can name a key without
        // providing a literal span. Match counts per file and exact key.
        for (key, found) in needed {
            let spans = editable.remove(&key).unwrap_or_default();
            if spans.len() != found.len() {
                let mut lines = BTreeMap::new();
                for line in spans {
                    *lines.entry(line).or_insert(0usize) += 1;
                }
                for line in found {
                    match lines.get_mut(&line) {
                        Some(n) if *n > 0 => *n -= 1,
                        _ => {
                            let place = format!("{}:{line}", name(path));
                            if !blocked.contains(&place) {
                                blocked.push(place);
                            }
                        }
                    }
                }
                if blocked.is_empty() {
                    blocked.push(name(path));
                }
            }
        }
        if !editable.is_empty() {
            blocked.push(name(path));
        }
        if !blocked.is_empty() {
            continue;
        }
        let mut after = String::with_capacity(before.len());
        let mut done = 0;
        for (line, edit) in lines {
            after.push_str(&before[done..edit.line.start]);
            after.push_str(&edit.after);
            done = edit.line.end;
            change.lines.push(TextLine {
                file: super::super::place(path),
                line,
                before: before[edit.line].into(),
                after: edit.after,
            });
        }
        after.push_str(&before[done..]);
        let named = |_, key| replacements.get(key).map_or(key, String::as_str);
        if !keys.cited_as(&after, named, cancel) {
            return Err(WriteProblem::Invalid.into());
        }
        if taken {
            plan.texts.push(Text {
                changes,
                path: path.clone(),
                before,
                after,
            });
        }
    }
    cancel.check().map_err(|_| WriteProblem::Cancelled)?;
    Ok((change.count != 0).then_some(change))
}

/// A text whose citations follow the merge.
pub(in crate::write) struct Text {
    pub changes: Vec<(usize, String)>,
    pub path: PathBuf,
    pub before: String,
    pub after: String,
}

impl Text {
    pub fn step(&self, list: Option<&crate::logbook::Step>) -> Result<crate::logbook::Step, WriteError> {
        use crate::logbook::text;
        let target = manuscript::target(&self.path)?;
        let places: Vec<_> = self.changes.iter().map(|(i, to)| (*i, to.as_str())).collect();
        let mut step = text::following(
            &target.resolved,
            &self.before,
            &self.after,
            text::Change::Keys(&places),
            list,
        )?;
        let file = super::super::place(&target.resolved);
        for edit in &mut step.edits {
            edit.spot = format!("{file} ({})", edit.spot);
        }
        Ok(step)
    }
}

/// What a merge writes, and the files it was made from.
pub(in crate::write) struct Merged {
    pub after: String,
    pub texts: Vec<Text>,
    pub inputs: Vec<(PathBuf, Fingerprint)>,
}

/// Write the merged list and the texts as one change, once the inputs are read
/// to be as the preview showed them.
pub(in crate::write) fn write(
    store: &Proposals,
    list: &Path,
    before: &str,
    merged: Merged,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let title = words("home-merge", &[]);
    merged.save(store, list, before, None, title, cancel)
}

impl Merged {
    pub(in crate::write) fn save(
        self,
        store: &Proposals,
        path: &Path,
        before: &str,
        paper: Option<&Path>,
        title: String,
        cancel: &Cancellation,
    ) -> Result<Fingerprint, WriteError> {
        use crate::logbook::{self, Document, Relied};
        let files = store.lock()?;
        let list = bib::target(Chosen::saved(path))?;
        let mut inputs = vec![Relied {
            document: Document::Bib {
                path: list.resolved.clone(),
            },
            spot: String::new(),
            print: Some(Fingerprint::of_bytes(before.as_bytes())),
        }];
        let mut targets = vec![list];
        for (path, print) in &self.inputs {
            let document = if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
                Document::Bib { path: path.clone() }
            } else if self.texts.iter().any(|text| text.path == *path) || paper.is_some() && inputs.len() == 1 {
                let paper = manuscript::target(path)?;
                let path = paper.resolved.clone();
                targets.push(paper);
                Document::Text { path }
            } else {
                Document::Text { path: path.clone() }
            };
            inputs.push(Relied {
                document,
                spot: String::new(),
                print: Some(print.clone()),
            });
        }
        // The source list stays intact. Add its papers before the texts
        // cite them. Undo restores the texts before asking who still cites them.
        let mut steps = Vec::new();
        let list = &targets[0];
        if self.after != before {
            steps.push(logbook::bib::step(&list.resolved, Some(before), &self.after)?);
        }
        for text in &self.texts {
            let list = steps
                .first()
                .filter(|step| matches!(step.document, Document::Bib { .. }));
            steps.push(text.step(list)?);
        }
        let check = || {
            super::super::cancelled(cancel)?;
            for target in &targets {
                if ibis_sources::real_path(&target.path).ok().as_ref() != Some(&target.resolved) {
                    return Err(WriteProblem::LinkMoved.into());
                }
            }
            bib::ours(&list.resolved)?;
            Ok(())
        };
        check()?;
        for step in &mut steps {
            let path = step.document.file().ok_or(WriteProblem::Invalid)?;

            step.document.carrier()?.settle(&files)?;
            if ibis_os::atomic_file::has_other_name(path).map_err(|_| WriteProblem::Unreadable)? {
                return Err(WriteProblem::HardLink.into());
            }
            if path
                .metadata()
                .map_err(|_| WriteProblem::Unreadable)?
                .permissions()
                .readonly()
            {
                return Err(WriteProblem::NotWritten.into());
            }
            step.relies.clone_from(&inputs);
        }
        if steps.is_empty() {
            return Err(WriteProblem::Invalid.into());
        }
        for step in &steps {
            let path = step.document.file().ok_or(WriteProblem::Invalid)?;
            let target = targets
                .iter()
                .find(|target| target.resolved == path)
                .ok_or(WriteProblem::Invalid)?;
            let original = self
                .texts
                .iter()
                .find(|text| text.path == target.path)
                .map_or(before, |text| &text.before);
            let backup = files.back_up(target, original)?;
            super::super::requests::prune_backups(&backup);
        }
        let action = if paper.is_some() { "carry" } else { "merge" };
        let mut plan = logbook::Change::by_person(action, title, steps)?;
        plan.undo = logbook::Undo::List {
            file: list.resolved.clone(),
            paper: paper
                .map(|path| manuscript::target(path).map(|p| p.resolved))
                .transpose()?,
        };
        let receipt = files.logbook().make(&files, plan, &check)?;
        if !Claim::all_done(&receipt.claims) {
            return Err(WriteError::naming(
                WriteProblem::MergeHalfway,
                receipt
                    .claims
                    .iter()
                    .filter(|claim| claim.is != ibis_core::contract::write::Became::Done)
                    .map(|claim| claim.spot.as_str()),
            ));
        }
        Ok(receipt.change)
    }
}
