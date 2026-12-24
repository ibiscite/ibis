//! The Library inspector and editor share this description. Only editable
//! text crosses back. The record and any extra name parts stay here.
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
pub(super) const KEY: &str = "citation-key";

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
    ("note", "home-local-notes", Multiline, &[]),
    (KEY, "local-key", Line, &[]),
];

fn type_label(words: Words, id: &str) -> String {
    match id {
        DEFAULT_TYPE => words.get("record-journal"),
        "paper-conference" => words.get("record-conference"),
        "document" => words.get("record-other"),
        "webpage" => words.get("record-web"),
        _ if TYPES.contains(&id) => words.with("row-item-type", &[("type", id)]),
        _ => id.into(),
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

fn person(i: usize, (role, v): (RecordRole, &Value)) -> RecordPerson {
    let n = Name::from_csl(v);
    let name = match n.literal {
        Some(name) => RecordName::Organization { name },
        None => RecordName::Person {
            family: n.family.unwrap_or_default(),
            given: n.given.unwrap_or_default(),
        },
    };
    RecordPerson {
        origin: Some(i),
        role,
        name,
    }
}

fn extra(record: &Record) -> BTreeSet<String> {
    let mut kept: BTreeSet<_> = record
        .csl
        .keys()
        .filter(|id| id.as_str() != "type" && !FIELDS.iter().any(|f| f.0 == *id) && !ROLES.iter().any(|r| r.1 == *id))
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

pub(super) fn details(
    record: &Record,
    words: Words,
    objects: &[LibraryObject],
    review: &merge::Review,
    sources: &[HomeLibrarySource],
    links: &[String],
    listed: &[Attachment],
) -> Vec<RecordProperty> {
    let mut rows = vec![];
    let mut push = |label: String, value: String, link: Option<String>| {
        if !value.is_empty() {
            rows.push(RecordProperty { label, value, link })
        }
    };
    push(words.get("peek-type"), type_label(words, field(record, "type")), None);
    for &(id, label, _, _) in FIELDS {
        let text = strip_markup(&value(record, id));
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
        }
    }
    push(words.get("record-aliases"), record.aliases.join(", "), None);
    for source in sources.iter().filter(|s| links.contains(&s.id)) {
        push(words.get("local-origin"), source.name.clone(), None);
    }
    let file = |a: &Attachment| {
        if !a.title.is_empty() {
            a.title.clone()
        } else if a.media_type == "application/pdf" {
            words.get("home-local-pdf")
        } else {
            a.media_type.clone()
        }
    };
    for attachment in listed {
        push(words.get("picker-row-files"), file(attachment), None);
    }
    for object in objects {
        match object {
            LibraryObject::Attachment(a)
                if a.parent.as_ref() == Some(&record.id) && review.resolve(&a.id) == Some(&a.id) =>
            {
                push(words.get("picker-row-files"), file(a), None);
            }
            LibraryObject::Note(n) if n.parent.as_ref() == Some(&record.id) && review.resolve(&n.id) == Some(&n.id) => {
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
    for key in extra(record) {
        if let Some(v) = record.csl.get(&key) {
            push(key, scalar(v), None)
        }
    }
    rows
}

impl Browse {
    pub(crate) fn record(&mut self, request: HomeRecordRequest, settings: &Path) -> Result<RecordForm, EngineError> {
        let words = Words(request.language);
        let id = request
            .draft
            .as_ref()
            .and_then(|d| d.original.as_ref().map(|o| &o.item))
            .or(request.item.as_ref());
        let Some(id) = id.cloned() else {
            return Ok(form(words, None, request.draft, None, false));
        };
        let (read, cache) = self.snapshot(settings)?;
        let revisions = Revisions::new(&read, &cache.review, &cache.objects)?;
        let prior = cache
            .objects
            .iter()
            .filter_map(LibraryObject::as_record)
            .find(|r| r.id == id);
        let original = if request.draft.is_none() {
            Some(HomeLibraryItem {
                item: id.clone(),
                revision: revisions.get(&id)?,
            })
        } else {
            None
        };
        let mut shown = form(words, prior, request.draft, original, revisions.key_only(&id));
        if let Some(o) = &shown.original
            && (cache.review.resolve(&id) != Some(&id) || revisions.get(&id).ok().as_ref() != Some(&o.revision))
        {
            shown.problem = Some(words.error(stale_edit()));
        }
        Ok(shown)
    }
}

pub(super) fn form(
    words: Words,
    prior: Option<&Record>,
    draft: Option<RecordDraft>,
    original: Option<HomeLibraryItem>,
    key_only: bool,
) -> RecordForm {
    let word = |id: &str| words.get(id);
    let saved = prior
        .map(|r| field(r, "type"))
        .filter(|t| !t.is_empty())
        .unwrap_or(DEFAULT_TYPE);
    let RecordDraft {
        original,
        item_type,
        people,
        values,
    } = draft.unwrap_or_else(|| RecordDraft {
        original,
        item_type: saved.into(),
        values: vec![],
        people: prior
            .into_iter()
            .flat_map(names)
            .enumerate()
            .map(|(i, v)| person(i, v))
            .collect(),
    });
    let mut types = vec![];
    for &id in TYPES.iter().chain([&saved, &item_type.as_str()]) {
        if !types.iter().any(|t: &RecordTypeChoice| t.id == id) {
            types.push(RecordTypeChoice {
                id: id.into(),
                label: type_label(words, id),
            });
        }
    }
    let fields = FIELDS
        .iter()
        .map(|&(id, label, control, applies)| {
            let value = values
                .iter()
                .find(|v| v.id == id)
                .map_or_else(|| prior.map_or_else(String::new, |r| value(r, id)), |v| v.value.clone());
            let visible = prior.is_some_and(|r| r.csl.contains_key(id))
                || applies.is_empty()
                || applies.contains(&item_type.as_str())
                || item_type == "document"
                || !TYPES.contains(&item_type.as_str());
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
    let kept = prior
        .map(|r| {
            let mut keys = extra(r);
            if !r.aliases.is_empty() {
                keys.insert(format!("{} ({})", word("record-aliases"), r.aliases.join(", ")));
            }
            keys.extend(r.identifiers.iter().map(|id| id.kind.to_uppercase()));
            keys
        })
        .filter(|keys| !keys.is_empty())
        .map(|keys| {
            words.with(
                "record-kept",
                &[("fields", &keys.into_iter().collect::<Vec<_>>().join(", "))],
            )
        });
    let editing = original.is_some();
    let mut form = RecordForm {
        original,
        item_type,
        types,
        fields,
        kept,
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
            save: word(if editing {
                "record-save"
            } else {
                "picker-online-confirm-save"
            }),
            cancel: word("home-cancel"),
            heading: word(if editing {
                "home-local-edit"
            } else {
                "home-add-reference"
            }),
        },
    };
    // The choices and fields we offer are also the ones we accept on save.
    if key_only {
        form.item_type = saved.into();
        form.types.clear();
        form.roles.clear();
        form.people.clear();
        form.fields.retain(|field| field.id == KEY);
    }
    form
}

fn update(csl: &mut Csl, key: &str, new: Option<Value>) {
    if let Some(v) = new {
        csl.insert(key.into(), v);
    } else {
        csl.remove(key);
    }
}

fn people(form: &mut RecordForm, words: Words, prior: Option<&Record>, csl: &mut Csl) {
    let originals: Vec<_> = prior.into_iter().flat_map(names).map(|(_, v)| v).collect();
    let mut seen = BTreeSet::new();
    for &(role, id, _) in ROLES {
        let mut out = vec![];
        for row in form.people.iter_mut().filter(|r| r.person.role == role) {
            let old = row
                .person
                .origin
                .and_then(|i| originals.get(i).filter(|_| seen.insert(i)))
                .copied();
            if row.person.origin.is_some() && old.is_none() {
                row.problem = Some(words.error(stale_edit()));
                continue;
            }
            let mut parts = old.and_then(Value::as_object).cloned().unwrap_or_default();
            let (family, given, literal) = match &row.person.name {
                RecordName::Person { family, given } => (family.as_str(), given.as_str(), ""),
                RecordName::Organization { name } => ("", "", name.as_str()),
            };
            if let Some(v) = old
                && let Some(i) = row.person.origin
                && person(i, (role, v)).name == row.person.name
            {
                out.push(v.clone());
                continue;
            }
            if [family, given, literal].iter().all(|v| v.trim().is_empty()) {
                row.problem = Some(words.get("record-empty-name"));
            }
            for (key, v) in [("family", family), ("given", given), ("literal", literal)] {
                if parts.get(key).and_then(Value::as_str).unwrap_or_default() == v {
                    continue;
                }
                if text(v, 4096).is_err() {
                    row.problem = Some(words.get("record-length"));
                }
                if v.trim().is_empty() {
                    parts.remove(key);
                } else {
                    parts.insert(key.into(), json!(v.trim()));
                }
            }
            out.push(Value::Object(parts));
        }
        if !out.is_empty() || csl.get(id).and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
            update(csl, id, (!out.is_empty()).then_some(Value::Array(out)));
        }
    }
}

pub(super) fn checked(form: &mut RecordForm, words: Words, prior: Option<&Record>) -> Option<(Csl, Option<String>)> {
    let mut csl = prior.map(|r| r.csl.clone()).unwrap_or_default();
    if !TYPES.contains(&form.item_type.as_str()) && prior.is_none_or(|r| field(r, "type") != form.item_type) {
        form.problem = Some(words.error(stale_edit()));
        return None;
    }
    if !form.types.is_empty() {
        csl.insert("type".into(), json!(form.item_type));
    }
    if !form.roles.is_empty() {
        people(form, words, prior, &mut csl);
    }
    let mut key = None;
    for f in &mut form.fields {
        let id = f.id.as_str();
        let v = f.value.trim();
        if id == "title" && v.is_empty() {
            f.problem = Some(words.get("record-empty-title"));
            continue;
        }
        if prior.is_some_and(|r| value(r, id) == f.value) {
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
        if id == KEY {
            if !v.is_empty() {
                if !ibis_core::contract::usable_citation_key(v) {
                    f.problem = Some(words.get("record-invalid-key"));
                }
                key = Some(v.into());
            }
            continue;
        }
        let new = match id {
            _ if v.is_empty() => None,
            "issued" => date(v).or_else(|| {
                f.problem = Some(words.get("record-invalid-date"));
                None
            }),
            "DOI" => identifier::public_doi(v).map(Value::String).or_else(|| {
                f.problem = Some(words.get("record-invalid-doi"));
                None
            }),
            _ if f.control == Multiline => Some(json!(f.value)),
            _ => Some(json!(v)),
        };
        update(&mut csl, id, new);
    }
    for field in &mut form.fields {
        field.visible |= field.problem.is_some();
    }
    if form.fields.iter().any(|f| f.problem.is_some()) || form.people.iter().any(|p| p.problem.is_some()) {
        None
    } else {
        Some((csl, key))
    }
}
