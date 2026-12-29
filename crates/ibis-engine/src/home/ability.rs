//! An ability's change on a card, drawn from nothing but what it would write.
use super::*;
use crate::abilities::{self, Ability, Answer, Form, Online, Origin, Report, Takes};
use crate::home::card::Held;
use ibis_core::contract::ability::{AbilityOffer, ShownChange, ShownEdit, ShownRows};
use ibis_core::contract::write::Claim;

#[derive(Clone)]
pub(super) struct Proposed {
    pub base: u64,
    pub revision: u64,
    request: AbilityRequest,
    /// The projects it could go to. The chosen one is in the request.
    projects: Vec<String>,
}

/// The Library pane can remain open behind a decision sheet.
pub(super) type Page = Arc<Mutex<Option<Reading>>>;
pub(super) struct Reading {
    base: u64,
    request: AbilityRequest,
    shown: ShownRows,
    revision: u64,
    comments: bool,
}

impl Reading {
    fn page(&self, words: Words) -> HomeResult {
        let shown = &self.shown;
        let mut rows = Vec::new();
        if let Some(label) = &shown.only_notes {
            rows.push(CardRow {
                id: "filter".into(),
                choice: Some(CardChoice {
                    options: vec![words.get("home-local-all"), label.clone()],
                    selected: usize::from(self.comments),
                }),
                ..Default::default()
            });
        }
        let focus = rows.first().map(|r| r.id.clone());
        let start = rows.len();
        for (index, item) in shown.rows.iter().enumerate() {
            if self.comments && item.note.is_none() {
                continue;
            }
            let action = item.opens.as_ref().map(|url| HomeAction {
                label_id: "home-open-reference".into(),
                label: item.heading.clone(),
                help: String::new(),
                target: HomeTarget::OpenLink { url: url.clone() },
                batch: None,
                line: None,
            });
            rows.push(CardRow {
                id: index.to_string(),
                heading: action.is_none().then(|| item.heading.clone()),
                action,
                title: (!item.text.is_empty()).then(|| item.text.clone()),
                details: item.note.clone().into_iter().collect(),
                ..Default::default()
            });
        }
        if rows.len() == start {
            rows.push(card::note("empty".into(), shown.empty.clone()));
        }
        HomeResult::Page {
            card: Box::new(HomeCard {
                base: self.base,
                revision: self.revision,
                heading: shown.title.clone(),
                message: shown.notice.clone(),
                focus,
                rows,
                buttons: vec![],
            }),
        }
    }
}

/// What a person can do with the chosen references.
pub(super) fn for_works(words: Words, saved: &settings::Settings, zotero: bool) -> Vec<AbilityOffer> {
    let projects = !settings::writings::taking(saved).is_empty();
    let offered = |ability: &&&Ability| {
        ability.takes.contains(&Takes::Works)
            && ability.reads.allows(zotero)
            && (projects || !ability.takes.contains(&Takes::Project))
    };
    abilities::ALL
        .iter()
        .filter(offered)
        .map(|ability| ability.offer(words))
        .collect()
}

impl Work {
    /// What a checked document offers, while every service it needs is on.
    pub(super) fn for_document(
        &self,
        path: &str,
        links: Option<&crate::OnlineDocument>,
    ) -> Result<Vec<Target>, String> {
        let mut offered = Vec::new();
        for ability in abilities::ALL {
            if !matches!(ability.run, abilities::Run::Plan(_))
                || !ability.takes.contains(&Takes::Document)
                || (ability.online != Online::Never && self.engine.online_for(ability.online, &self.cancel).is_err())
            {
                continue;
            }
            if let Some(offer) = ability.offer_if {
                let Some(links) = links else { continue };
                if !offer(links, &self.cancel).map_err(|error| self.words.error(error))? {
                    continue;
                }
            }
            let mut request = AbilityRequest::of(ability.id);
            request.document = Some(path.into());
            offered.push(Target::Ability { request, shown: None });
        }
        Ok(offered)
    }

    #[allow(dead_code, reason = "a review may be removed")]
    pub(crate) fn offered_document(&self, request: &AbilityRequest) -> Result<HomeDocument, String> {
        self.standing(&document_path(request))
    }

    /// A second file is the only value accepted by a file button. The original
    /// document comes from the selection the engine published with that button.
    pub(super) fn with_file(&self, id: &str, path: &str, values: &[RecordValue]) -> Result<HomeResult, String> {
        let changed = || self.words.get("home-report-changed");
        let [file] = values else { return Err(changed()) };
        let ability = abilities::find(id).ok_or_else(changed)?;
        let abilities::Run::WithFile { run, .. } = ability.run else {
            return Err(changed());
        };
        if file.id != "file" || !ability.accepts_file(Path::new(&file.value)) {
            return Err(changed());
        }
        self.phase("home-checking")?;
        let document = self.standing(path)?;
        run(
            self,
            document::absolute(&document.path, self.words)?,
            document::absolute(&file.value, self.words)?,
            &self.cancel,
        )
    }

    /// Only the lines the form showed are kept.
    pub(super) fn answer_form(
        &self,
        mut request: AbilityRequest,
        shown: Fingerprint,
        values: Vec<RecordValue>,
    ) -> Result<HomeResult, String> {
        request.answers = values.into_iter().map(|value| (value.id, value.value)).collect();
        self.run_on_document(request, Some(shown))
    }

    pub(super) fn run_on_document(
        &self,
        request: AbilityRequest,
        shown: Option<Fingerprint>,
    ) -> Result<HomeResult, String> {
        if request.url.is_some() || shown.is_some() || !request.answers.is_empty() {
            self.phase(&format!("{}-running", request.id))?;
        }
        if let Some(ability) = abilities::find(&request.id)
            && let abilities::Run::Review { run, .. } = ability.run
        {
            if shown.is_some() || ability.takes.contains(&Takes::SecondFile) != request.second.is_some() {
                return Err(self.words.get("home-report-changed"));
            }
            return run(self, request);
        }
        let ran = self
            .engine
            .run_ability(&request, self.words.0, Origin::Window(shown), &self.cancel);
        match ran.map_err(|error| self.words.error(error))?.value {
            Answer::Ask { wrong, form, .. } => self.form(request, wrong, form),
            Answer::Open { uri, text, .. } => uri
                .filter(|url| crate::actions::home::web_link(url))
                .map(|uri| HomeResult::Open { uri })
                .ok_or(text),
            Answer::Report(found) => self.found(request, found),
            Answer::Rows(_) | Answer::Change(_) => Err(self.words.get("home-report-changed")),
        }
    }

    /// Ask what the ability has to know, and say what goes where before anything is sent.
    fn form(&self, mut request: AbilityRequest, wrong: Option<&str>, form: Form) -> Result<HomeResult, String> {
        let ability = abilities::find(&request.id).ok_or_else(|| self.words.get("home-report-changed"))?;
        let said = |name: &str| self.words.get(&format!("{}-{name}", ability.id));
        let answers = std::mem::take(&mut request.answers);
        let mut report = document::plain_report(form.message.unwrap_or_else(|| said("ask")), Vec::new());
        let shown = Some(match form.shown {
            Some(shown) => shown,
            None => abilities::fingerprint(&form.citations).map_err(|error| self.words.error(error))?,
        });
        report.citations = form
            .citations
            .into_iter()
            .map(|text| HomeCitation {
                text,
                revisions: Vec::new(),
                place: String::new(),
                items: Vec::new(),
                works: Vec::new(),
            })
            .collect();
        let fields = ability.asks.iter().map(|asked| RecordField {
            id: asked.name.to_owned(),
            label: said(asked.name),
            value: answers
                .get(asked.name)
                .or_else(|| form.defaults.get(asked.name))
                .cloned()
                .unwrap_or_default(),
            control: asked.control,
            visible: true,
            problem: (Some(asked.name) == wrong && !answers.is_empty()).then(|| said(&format!("bad-{}", asked.name))),
        });
        let path = document_path(&request);
        report.form = Some(Box::new(HomeForm {
            fields: fields.collect(),
            submit: said("send"),
            help: said("send-help"),
            offer: self.offer(Target::Ability { request, shown }),
        }));
        report.actions.push(self.action(Target::BackToCheck { path }));
        Ok(HomeResult::Report { report })
    }

    fn found(&self, mut request: AbilityRequest, found: Report) -> Result<HomeResult, String> {
        let findings = found.findings.into_iter().map(|finding| HomeFinding {
            kind: finding.kind,
            text: finding.text,
            place: None,
            location: None,
            action: finding
                .opens
                .filter(|url| crate::actions::home::web_link(url))
                .map(|url| self.action(Target::OpenLink { url })),
        });
        let path = document_path(&request);
        let mut report = document::plain_report(found.summary, findings.collect());
        if request.quotation.is_some() {
            report.note = (!found.notes.is_empty()).then(|| found.notes.join(" "));
        } else {
            // With the message, so every window shows what was left out.
            report.message = std::iter::once(report.message)
                .chain(found.notes)
                .collect::<Vec<_>>()
                .join(" ");
            request.answers.clear();
            report
                .actions
                .push(self.action(Target::Ability { request, shown: None }));
        }
        report.actions.push(self.action(Target::BackToCheck { path }));
        Ok(HomeResult::Report { report })
    }

    pub(super) fn run_ability(&self, id: String, items: Vec<ItemRef>) -> Result<HomeResult, String> {
        let mut request = AbilityRequest::of(&id);
        request.items = items.into_iter().map(ItemSelector::Id).collect();
        let mut projects = Vec::new();
        if abilities::find(&id).is_some_and(|ability| ability.takes.contains(&Takes::Project)) {
            let loaded = settings::load(&self.settings);
            projects = loaded.cites().map(settings::writings::taking).unwrap_or_default();
            request.project = projects.first().cloned();
            if projects.is_empty() {
                return Err(self.words.get("home-report-changed"));
            }
        }
        self.propose(Proposed {
            base: 0,
            revision: 0,
            request,
            projects,
        })
    }

    pub(super) fn filter_page(&self, revision: u64, row: &str, option: usize) -> Option<HomeResult> {
        let mut page = self.page.recover_lock();
        let reading = page
            .as_mut()
            .filter(|p| (p.base == revision || p.revision == revision) && p.shown.only_notes.is_some())?;
        if row != "filter" || option > 1 {
            return None;
        }
        reading.revision = offers::revision().ok()?;
        reading.comments = option == 1;
        Some(reading.page(self.words))
    }

    pub(super) fn refresh_page(&self, revision: u64) -> Result<HomeResult, String> {
        let (request, comments, base) = self
            .page
            .recover_lock()
            .as_ref()
            .filter(|p| p.base == revision || p.revision == revision)
            .map(|p| (p.request.clone(), p.comments, p.base))
            .ok_or_else(|| self.card_ended())?;
        let result = self
            .engine
            .ability(&request, self.words.0, &self.cancel)
            .map_err(|error| self.words.error(error))?;
        let AbilityAnswer::Rows(shown) = result.value else {
            return Err(self.card_ended());
        };
        self.show_page(request, shown, comments, Some(base))
    }

    fn show_page(
        &self,
        request: AbilityRequest,
        shown: ShownRows,
        comments: bool,
        base: Option<u64>,
    ) -> Result<HomeResult, String> {
        let revision = offers::revision().map_err(|error| self.words.error(error))?;
        let reading = Reading {
            base: base.unwrap_or(revision),
            request,
            shown,
            revision,
            comments,
        };
        let result = reading.page(self.words);
        *self.page.recover_lock() = Some(reading);
        Ok(result)
    }

    pub(super) fn answer_ability(&self, mut held: Proposed, act: &CardAct) -> Result<HomeResult, String> {
        match act {
            CardAct::Set { row, on } => {
                let project = row.parse().ok().and_then(|row: usize| held.projects.get(row));
                let project = project.ok_or_else(|| self.card_ended())?;
                // Exactly one project. Clicking the selected one keeps it selected.
                if *on {
                    held.request.project = Some(project.clone());
                }
                // A new preview needs its own yes.
                held.request.yes = None;
                self.propose(held)
            }
            CardAct::Press {
                button: CardRole::Main,
                file: None,
            } if held.request.yes.is_some() => self.propose(held),
            _ => Err(self.card_ended()),
        }
    }

    /// Show what the request would change, or make it when it brings a yes.
    fn propose(&self, mut held: Proposed) -> Result<HomeResult, String> {
        let agreed = held.request.yes.is_some();
        let ran = self.engine.ability(&held.request, self.words.0, &self.cancel);
        let change = match ran.map_err(|error| self.words.error(error))?.value {
            AbilityAnswer::Rows(rows) => return self.show_page(held.request, rows, false, None),
            AbilityAnswer::Change(change) => change,
            // The Share sheet offers those, with a pack.
            AbilityAnswer::Send(_) => return Err(self.card_ended()),
            AbilityAnswer::Report(_) => return Err(self.words.get("home-report-changed")),
        };
        if agreed {
            *self.card.recover_lock() = None;
            if held.request.project.is_some()
                && let Some(made) = &change.made
            {
                self.remember_project(made);
            }
            let whole = Claim::all_done(&change.claims);
            return Ok(HomeResult::LibraryChanged {
                problem: !whole,
                message: match whole {
                    true => self.words.with("home-change-made", &[("change", &change.title)]),
                    false => crate::catalogue::left(Some(self.words.0), &[], &change.claims).unwrap_or_default(),
                },
                items: Vec::new(),
                undo: change.made.and_then(|made| self.undoable(&made)),
            });
        }
        held.request.yes = change.yes.clone();
        // A press is only for the card it was made on.
        held.revision = offers::revision().map_err(|error| self.words.error(error))?;
        if held.base == 0 {
            held.base = held.revision;
        }
        let card = self.change_card(&held, &change);
        *self.card.recover_lock() = Some(Held::Ability(Box::new(held)));
        Ok(HomeResult::Card { card: Box::new(card) })
    }

    fn change_card(&self, held: &Proposed, change: &ShownChange) -> HomeCard {
        let mut rows = Vec::new();
        if held.projects.len() > 1 {
            rows.extend(held.projects.iter().enumerate().map(|(place, project)| CardRow {
                id: place.to_string(),
                tick: Some(CardTick {
                    on: held.request.project.as_ref() == Some(project),
                    enabled: true,
                }),
                title: Some(project.clone()),
                ..Default::default()
            }));
        }
        for (place, document) in change.documents.iter().enumerate() {
            rows.push(CardRow {
                id: format!("document-{place}"),
                heading: Some(document.name.clone()),
                details: document.edits.iter().flat_map(lines).collect(),
                ..Default::default()
            });
        }
        let mut buttons = Vec::new();
        if change.yes.is_some() {
            buttons.push(card::button(CardRole::Main, self.words.get("ai-change-yes"), true));
        }
        buttons.push(card::button(CardRole::Cancel, self.words.get("home-cancel"), true));
        let chosen = rows.iter().find(|row| row.tick.is_some_and(|tick| tick.on));
        HomeCard {
            base: held.base,
            revision: held.revision,
            heading: change.title.clone(),
            message: (!change.notices.is_empty()).then(|| change.notices.join(" ")),
            focus: chosen.map(|row| row.id.clone()),
            rows,
            buttons,
        }
    }
}

fn document_path(request: &AbilityRequest) -> String {
    let path = request.document.as_deref().unwrap_or(Path::new(""));
    path.to_string_lossy().into_owned()
}

/// What is new stands alone. What replaces something shows both.
fn lines(edit: &ShownEdit) -> Vec<String> {
    let signed = |sign: &str, text: &Option<String>| -> Vec<String> {
        let text = text.as_deref().unwrap_or_default();
        text.lines().map(|line| format!("{sign}{line}")).collect()
    };
    match &edit.before {
        None => signed("", &edit.after),
        Some(_) => [signed("- ", &edit.before), signed("+ ", &edit.after)].concat(),
    }
}

#[test]
fn reading_week_filters_the_shown_marks_and_keeps_the_links() {
    use ibis_core::contract::ability::ShownRow;
    let dir = tempfile::tempdir().unwrap();
    let work = Work::local(
        &dir.path().join("settings.json"),
        Words(Language::English),
        Engine::new().unwrap(),
    );
    let mark = |note| ShownRow {
        heading: "The Atlas".into(),
        text: "Blue lakes".into(),
        note,
        opens: Some("zotero://open-pdf/library/items/FAKEITEM?page=4".into()),
        item: None,
        facts: vec![],
    };
    let mut shown = ShownRows {
        title: "Reading Week".into(),
        empty: "Nothing here".into(),
        only_notes: Some("Only marks with comments".into()),
        notice: Some("This week".into()),
        rows: vec![mark(None), mark(Some("Compare maps".into()))],
    };
    let page = |result| match result {
        HomeResult::Page { card } => card,
        _ => panic!("expected a page"),
    };
    let all = page(
        work.show_page(AbilityRequest::of("reading-week"), shown.clone(), false, None)
            .unwrap(),
    );
    assert_eq!(all.rows.len(), 3);
    let filter = |revision, option| {
        page(
            work.answer_held(
                None,
                revision,
                &CardAct::Choose {
                    row: "filter".into(),
                    option,
                },
                &[],
            )
            .unwrap(),
        )
    };
    let noted = filter(all.revision, 1);
    assert_eq!(noted.rows.len(), 2);
    assert_eq!(noted.rows[0].choice.as_ref().unwrap().selected, 1);
    assert_eq!(noted.rows[1].details, ["Compare maps"]);
    assert_eq!(noted.rows[1].title.as_deref(), Some("Blue lakes"));
    assert!(
        matches!(&noted.rows[1].action.as_ref().unwrap().target, HomeTarget::OpenLink {url} if url.ends_with("?page=4"))
    );
    assert_eq!(filter(noted.revision, 0).rows.len(), 3);
    shown.rows.pop();
    let none = page(
        work.show_page(AbilityRequest::of("reading-week"), shown, true, None)
            .unwrap(),
    );
    assert_eq!(none.message.as_deref(), Some("This week"));
    assert_eq!(none.rows[1].details, ["Nothing here"]);
}
