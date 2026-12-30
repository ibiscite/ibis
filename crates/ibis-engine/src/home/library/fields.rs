//! What the Library says about a reference, and the form for a new one.
use super::*;
use RecordControl::*;
use ibis_core::{
    identifier,
    model::{Name, strip_markup},
};

pub(super) const DEFAULT_TYPE: &str = "article-journal";
const TYPES: &[&str] = &[
    DEFAULT_TYPE,
    "book",
    "chapter",
    "paper-conference",
    "thesis",
    "report",
    "webpage",
    "dataset",
    "software",
    "document",
];
const ROLES: &[(RecordRole, &str, &str)] = &[
    (RecordRole::Author, "author", "home-local-author"),
    (RecordRole::Editor, "editor", "record-editor"),
    (RecordRole::Translator, "translator", "record-translator"),
];
pub(crate) const KEY: &str = "citation-key";

// An empty type list means all types. Other and unfamiliar types offer all fields.
const FIELDS: &[(&str, &str, RecordControl, &[&str])] = &[
    ("title", "home-local-title", Line, &[]),
    ("issued", "record-date", Date, &[]),
    (
        "container-title",
        "local-venue",
        Line,
        &[DEFAULT_TYPE, "chapter", "paper-conference", "webpage"],
    ),
    (
        "volume",
        "locator-volume",
        Line,
        &[DEFAULT_TYPE, "book", "chapter", "paper-conference"],
    ),
    ("issue", "locator-issue", Line, &[DEFAULT_TYPE]),
    (
        "page",
        "preview-pages",
        Line,
        &[DEFAULT_TYPE, "chapter", "paper-conference"],
    ),
    (
        "publisher",
        "record-publisher",
        Line,
        &[
            "book",
            "chapter",
            "paper-conference",
            "thesis",
            "report",
            "dataset",
            "software",
        ],
    ),
    ("DOI", "settings-doi-field", Line, &[]),
    (
        "ISBN",
        "record-isbn",
        Line,
        &["book", "chapter", "paper-conference", "report"],
    ),
    ("URL", "record-url", Web, &[]),
    ("abstract", "record-abstract", Multiline, &[]),
    (KEY, "local-key", Line, &[]),
];

pub(super) fn type_label(words: Words, id: &str) -> String {
    match id {
        DEFAULT_TYPE => words.get("record-journal"),
        "paper-conference" => words.get("record-conference"),
        "document" => words.get("record-other"),
        "webpage" => words.get("record-web"),
        _ => {
            let label = words.with("row-item-type", &[("type", id)]);
            if label.is_empty() { id.into() } else { label }
        }
    }
}

fn date_text(value: &Value) -> String {
    if let Some(parts) = value["date-parts"].as_array() {
        return parts
            .iter()
            .filter_map(Value::as_array)
            .map(|date| {
                date.iter()
                    .enumerate()
                    .map(|(i, n)| {
                        let s = scalar(n);
                        if i == 0 { format!("{s:0>4}") } else { format!("{s:0>2}") }
                    })
                    .collect::<Vec<_>>()
                    .join("-")
            })
            .collect::<Vec<_>>()
            .join("–");
    }
    value["literal"]
        .as_str()
        .or_else(|| value["raw"].as_str())
        .map_or_else(|| scalar(value), str::to_owned)
}

// Jiff checks the calendar. Supply missing components only for validation,
// never for storage. More elaborate imported dates remain the original CSL.
fn date(text: &str) -> Option<Value> {
    if text.chars().any(char::is_alphabetic) && !text.chars().any(char::is_numeric) {
        return Some(json!({"literal":text}));
    }
    let full = match text.len() {
        4 => format!("{text}-01-01"),
        7 => format!("{text}-01"),
        10 => text.to_owned(),
        _ => return None,
    };
    let checked = full.parse::<jiff::civil::Date>().ok()?;
    if checked.to_string() != full {
        return None;
    }
    let mut parts = vec![checked.year()];
    if text.len() >= 7 {
        parts.push(checked.month().into())
    }
    if text.len() == 10 {
        parts.push(checked.day().into())
    }
    Some(json!({"date-parts":[parts]}))
}

fn scalar(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}

fn value(record: &Record, id: &str) -> String {
    if id == KEY {
        return record.citation_key().ok().flatten().unwrap_or_default().into();
    }
    record
        .csl
        .get(id)
        .map_or_else(String::new, |v| if id == "issued" { date_text(v) } else { scalar(v) })
}

fn names(record: &Record) -> impl Iterator<Item = (RecordRole, &Value)> {
    ROLES.iter().flat_map(|&(role, id, _)| {
        record
            .csl
            .get(id)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(move |v| (role, v))
    })
}

fn extra(record: &Record) -> BTreeSet<String> {
    let mut kept: BTreeSet<_> = record
        .csl
        .keys()
        .filter(|id| {
            id.as_str() != "type"
                && !FIELDS.iter().any(|f| f.0 == *id)
                && *id != "note"
                && !ROLES.iter().any(|r| r.1 == *id)
        })
        .cloned()
        .collect();
    for (_, v) in names(record) {
        if let Some(parts) = v.as_object() {
            kept.extend(
                parts
                    .keys()
                    .filter(|k| !matches!(k.as_str(), "family" | "given" | "literal"))
                    .cloned(),
            );
        }
    }
    if let Some(v) = record.csl.get("issued").and_then(Value::as_object) {
        kept.extend(
            v.keys()
                .filter(|k| !matches!(k.as_str(), "date-parts" | "literal" | "raw"))
                .cloned(),
        );
    }
    kept
}

pub(super) fn details<'a>(
    record: &Record,
    words: Words,
    objects: impl Iterator<Item = &'a LibraryObject>,
) -> Vec<RecordProperty> {
    let mut rows = vec![];
    let mut push = |label: String, value: String, link: Option<String>| {
        if !value.is_empty() {
            rows.push(RecordProperty { label, value, link })
        }
    };

    for &(id, label, _, _) in FIELDS {
        let text = if id == "title" {
            record.summary().title.unwrap_or_default()
        } else {
            strip_markup(&value(record, id))
        };
        let link = match id {
            "DOI" => identifier::parse_query(&text)
                .filter(|id| id.kind == "doi")
                .and_then(|id| id.public_link()),
            "URL" if crate::actions::home::web_link(&text) => Some(text.clone()),
            _ => None,
        };
        push(words.get(label), text, link);
        if id == "title" {
            for &(_, key, label) in ROLES {
                if let Some(list) = record.csl.get(key).and_then(Value::as_array) {
                    for name in list {
                        push(words.get(label), Name::from_csl(name).display(), None)
                    }
                }
            }
            push(words.get("peek-type"), type_label(words, field(record, "type")), None);
        }
    }
    push(
        words.get("home-local-notes"),
        strip_markup(&value(record, "note")),
        None,
    );
    push(words.get("record-aliases"), record.aliases.join(", "), None);
    let file = |a: &Attachment| {
        if !a.title.is_empty() {
            a.title.clone()
        } else if a.media_type == "application/pdf" {
            words.get("home-local-pdf")
        } else {
            a.media_type.clone()
        }
    };
    for object in objects {
        match object {
            LibraryObject::Attachment(a) if a.parent.as_ref() == Some(&record.id) => {
                push(words.get("picker-row-files"), file(a), None);
            }
            LibraryObject::Note(n) if n.parent.as_ref() == Some(&record.id) => {
                push(words.get("home-local-notes"), n.text.clone(), None);
            }
            _ => {}
        }
    }
    for identifier in &record.identifiers {
        push(
            identifier.kind.to_uppercase(),
            identifier.value.clone(),
            identifier
                .public_link()
                .filter(|url| crate::actions::home::web_link(url)),
        );
    }
    // What only a program reads, such as the source's own number, says nothing here.
    for key in extra(record).into_iter().filter(|key| key != "id") {
        match record.csl.get(&key) {
            Some(date @ Value::Object(_)) if key == "accessed" => {
                push(words.get("record-accessed"), date_text(date), None);
            }
            Some(v @ (Value::String(_) | Value::Number(_))) => push(key, scalar(v), None),
            _ => {}
        }
    }
    rows
}

pub fn record_form(request: HomeRecordRequest) -> RecordForm {
    form(Words(request.language), request.draft)
}

fn applies(item_type: &str, types: &[&str]) -> bool {
    types.is_empty() || types.contains(&item_type) || item_type == "document"
}

pub(crate) fn form(words: Words, draft: Option<RecordDraft>) -> RecordForm {
    let word = |id: &str| words.get(id);
    let RecordDraft {
        item_type,
        people,
        values,
    } = draft.unwrap_or_else(|| RecordDraft {
        item_type: DEFAULT_TYPE.into(),
        values: vec![],
        people: vec![],
    });
    let types = TYPES
        .iter()
        .map(|&id| RecordTypeChoice {
            id: id.into(),
            label: type_label(words, id),
        })
        .collect();
    let fields = FIELDS
        .iter()
        .map(|&(id, label, control, kinds)| {
            let value = values
                .iter()
                .find(|v| v.id == id)
                .map_or_else(String::new, |v| v.value.clone());
            let visible = applies(&item_type, kinds);
            RecordField {
                id: id.into(),
                label: word(label),
                value,
                control,
                visible,
                problem: None,
            }
        })
        .collect();
    RecordForm {
        item_type,
        types,
        fields,
        problem: None,
        roles: ROLES
            .iter()
            .map(|&(role, _, label)| RecordRoleChoice {
                role,
                label: word(label),
            })
            .collect(),
        people: people
            .into_iter()
            .map(|person| RecordCreator { person, problem: None })
            .collect(),
        words: RecordWords {
            kind: word("peek-type"),
            people: word("record-people"),
            details: word("picker-details"),
            longer: word("record-longer"),
            person: word("record-person"),
            organization: word("record-organization"),
            role: word("record-role"),
            family: word("record-family"),
            given: word("record-given"),
            name: word("home-local-name"),
            add_person: word("record-add-person"),
            remove: word("session-remove"),
            up: word("record-up"),
            down: word("record-down"),
            save: word("picker-online-confirm-save"),
            cancel: word("home-cancel"),
            heading: word("home-add-reference"),
        },
    }
}

/// The CSL of what was typed, and its citation key when one was. `None` leaves
/// the problems in the form.
pub(crate) fn checked(form: &mut RecordForm, words: Words) -> Option<(Csl, Option<String>)> {
    let mut csl = Csl::new();
    if !TYPES.contains(&form.item_type.as_str()) {
        form.problem = Some(words.error(stale()));
        return None;
    }
    csl.insert("type".into(), json!(form.item_type));
    for &(role, id, _) in ROLES {
        let mut names = vec![];
        for row in form.people.iter_mut().filter(|row| row.person.role == role) {
            let parts = match &row.person.name {
                RecordName::Person { family, given } => vec![("family", family), ("given", given)],
                RecordName::Organization { name } => vec![("literal", name)],
            };
            if parts.iter().any(|(_, part)| text(part, 4096).is_err()) {
                row.problem = Some(words.get("record-length"));
            }
            let parts = parts.into_iter().map(|(key, part)| (key, part.trim()));
            let name: serde_json::Map<_, _> = parts
                .filter(|(_, part)| !part.is_empty())
                .map(|(key, part)| (key.to_owned(), json!(part)))
                .collect();
            if name.is_empty() {
                row.problem = Some(words.get("record-empty-name"));
            }
            names.push(Value::Object(name));
        }
        if !names.is_empty() {
            csl.insert(id.into(), Value::Array(names));
        }
    }
    let mut key = None;
    for f in &mut form.fields {
        let id = f.id.as_str();
        if !FIELDS
            .iter()
            .any(|&(field, _, _, kinds)| field == id && applies(&form.item_type, kinds))
        {
            continue;
        }
        let v = f.value.trim();
        if id == "title" && crate::online::lookup_input::identifier_title(v) {
            f.problem = Some(words.get("picker-flag-needs-title"));
            continue;
        }
        if id == "title" && v.is_empty() {
            f.problem = Some(words.get("record-empty-title"));
            continue;
        }
        let limit = match (id, f.control) {
            (KEY, _) => 256,
            (_, Multiline) => 64 * 1024,
            (_, Date) => 128,
            _ => 4096,
        };
        if text(v, limit).is_err() {
            f.problem = Some(words.get("record-length"));
            continue;
        }
        if v.is_empty() {
            continue;
        }
        let new = match id {
            KEY => {
                if !ibis_core::contract::usable_citation_key(v) {
                    f.problem = Some(words.get("record-invalid-key"));
                }
                key = Some(v.to_owned());
                continue;
            }
            "issued" => date(v).ok_or("record-invalid-date"),
            "DOI" => identifier::public_doi(v).map(Value::String).ok_or("record-invalid-doi"),
            _ if f.control == Multiline => Ok(json!(f.value)),
            _ => Ok(json!(v)),
        };
        match new {
            Ok(new) => {
                csl.insert(id.into(), new);
            }
            Err(problem) => f.problem = Some(words.get(problem)),
        }
    }
    for field in &mut form.fields {
        field.visible |= field.problem.is_some();
    }
    let fine = form.fields.iter().all(|f| f.problem.is_none()) && form.people.iter().all(|p| p.problem.is_none());
    fine.then_some((csl, key))
}
