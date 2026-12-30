//! Random typing, presses on old and new screens, answers in any order and reloads.
use super::*;
use crate::{Cancellation, Engine};
use ibis_core::destination::{AppId, System};
use std::collections::HashMap;
use std::path::PathBuf;

/// A session over the real search. Answers come when the test asks for them.
pub(super) struct Desk {
    folder: tempfile::TempDir,
    pub(super) engine: Engine,
    pub session: Session,
    jobs: Vec<(u64, Question)>,
    late: Vec<(u64, Question)>,
    typed: u64,
    readings: u64,
    drawn: crate::picker::Entries,
    pub saved: Option<PickerDraft>,
    pub orders: Vec<Order>,
    pub tasks: Vec<ibis_core::contract::picking::PickerTask>,
    last: u64,
}

pub(super) fn app(id: &str) -> AppId {
    AppId {
        system: System::Macos,
        id: id.into(),
    }
}

impl Desk {
    pub fn new(library: &str) -> Self {
        let mut desk = Self {
            folder: tempfile::tempdir().unwrap(),
            engine: Engine::new().unwrap(),
            session: Session::new(1, Language::English, Vec::new()),
            jobs: Vec::new(),
            late: vec![],
            typed: 0,
            tasks: vec![],
            readings: 0,
            drawn: Default::default(),
            saved: None,
            orders: Vec::new(),
            last: 0,
        };
        desk.reload(library);
        desk.input(Input::Front(Front {
            app: Some(app("com.apple.TextEdit")),
            pastes: true,
            format: Some("apa".into()),
            ..Front::default()
        }));
        desk.settle();
        desk
    }

    /// Ibis starts again over the same library.
    pub fn restart(&mut self) -> Session {
        let earlier = std::mem::replace(&mut self.session, Session::new(1, Language::English, Vec::new()));
        self.jobs.clear();
        self.typed = 0;
        self.input(Input::Library(Some(known::Library { reading: self.readings })));
        earlier
    }

    fn path(&self) -> PathBuf {
        self.folder.path().join("invented.bib")
    }

    pub fn item(&self, key: &str) -> ItemRef {
        self.engine.snapshot().unwrap().unique_key_owner(key).unwrap().clone()
    }

    pub fn input(&mut self, input: Input) {
        for out in self.session.step(input) {
            match out {
                Out::Start(job, question) => {
                    assert!(
                        !matches!(question, Question::Lookup(..)),
                        "no press allowed online work"
                    );
                    self.jobs.push((job, question));
                }
                Out::Stop(job) => {
                    if let Some(i) = self.jobs.iter().position(|(running, _)| *running == job) {
                        self.late.push(self.jobs.remove(i));
                    }
                }
                Out::Save(kept) => self.saved = Some(kept),
                Out::Deliver(order) => self.orders.push(order),
                Out::Task(task) => self.tasks.push(task),
                Out::SetField { text, replaces } => assert!(text.is_empty() && replaces == self.typed),
                _ => panic!("unexpected external action"),
            }
        }
    }

    pub fn read(&mut self, library: &str) {
        std::fs::write(self.path(), library).unwrap();
        self.engine.open_file(&self.path(), &Cancellation::default()).unwrap();
        self.readings += 1;
        self.input(Input::Library(Some(known::Library { reading: self.readings })));
    }

    pub fn reload(&mut self, library: &str) {
        self.read(library);
        self.settle();
    }

    fn answer(&mut self, at: usize) {
        let (job, question) = self.jobs.remove(at);
        let answer = known::answer(&self.engine, &mut self.drawn, &question, None, &Cancellation::default());
        self.input(Input::Answer {
            job,
            answer: Box::new(answer),
        });
    }

    /// Everything but the citation, which is still being written.
    pub fn settle_rows(&mut self) -> Arc<Screen> {
        while let Some(at) = self.jobs.iter().position(|(_, q)| !matches!(q, Question::Citation(_))) {
            self.answer(at);
        }
        self.screen()
    }

    pub fn screen(&mut self) -> Arc<Screen> {
        let screen = Arc::new(self.session.view());
        self.session.remember(screen.shown.clone());
        self.last = screen.shown.number;
        screen
    }

    pub fn settle(&mut self) -> Arc<Screen> {
        while !self.jobs.is_empty() {
            self.answer(0);
        }
        self.screen()
    }

    pub fn type_only(&mut self, text: &str) {
        self.typed += 1;
        let (text, number) = (text.to_owned(), self.typed);
        self.input(Input::Typed { text, number });
    }

    pub fn search(&mut self, text: &str) -> Arc<Screen> {
        self.type_only(text);
        self.settle()
    }

    pub fn press_on(&mut self, screen: u64, what: Press) {
        self.input(Input::Press {
            opening: 1,
            screen,
            what,
        });
    }

    /// A press on the last screen that was drawn, with no answer since.
    pub fn press(&mut self, what: Press) -> Arc<Screen> {
        self.press_on(self.last, what);
        self.settle()
    }

    pub fn shelf(&self) -> Vec<u64> {
        self.session.person.draft.order()
    }
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> Option<&'a T> {
        (!from.is_empty()).then(|| &from[self.roll(from.len())])
    }
}

const TITLES: [&str; 6] = [
    "Quartz Atlas",
    "Quartz Census",
    "Tide Tables",
    "Lantern Makers",
    "Tide Quartz",
    "Salt Roads",
];
const WORDS: [&str; 9] = [
    " quartz", " tide", " vale", " salt", " nothing", ", p. 4", "; ", "; ", " see",
];

fn library(dice: &mut Dice) -> String {
    let mut text = String::new();
    for (key, default_title) in TITLES.into_iter().enumerate() {
        if dice.roll(6) > 0 {
            let title = if dice.roll(8) == 0 {
                TITLES[dice.roll(TITLES.len())]
            } else {
                default_title
            };
            text += &format!(
                "@book{{key{key}, title={{{title}}}, author={{Vale, Mira}}, year={{20{}}}}}\n",
                10 + key
            );
        }
    }
    text + "@book{always, title={Salt}, author={Reed, Una}, year={1999}}\n"
}

/// How many references were added on the way.
fn run(seed: u64) -> usize {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let first = library(&mut dice);
    let mut desk = Desk::new(&first);
    let mut screens = vec![desk.screen()];
    let mut text = String::new();
    // What the last citing press may put on the shelf.
    let mut allowed: Option<Offer> = None;
    let mut added = 0;
    let mut grant: Option<Offer> = None;
    // The shelf as each order left.
    let mut sent: HashMap<u64, (Offer, Vec<u64>)> = HashMap::new();
    for step in 0..120 {
        let shelf = desk.shelf();
        let field = desk.session.person.field.text().to_owned();
        let mut took_out = false;
        let mut answered = false;
        let orders = desk.orders.len();
        let mut arrived = Vec::new();
        match dice.roll(10) {
            0..=1 => {
                match dice.roll(5) {
                    0 | 1 => text = WORDS[dice.roll(4)].trim().to_owned(),
                    2 => _ = text.pop(),
                    _ => text += WORDS[dice.roll(WORDS.len())],
                }
                desk.type_only(&text);
                allowed = None;
                grant = None;
            }
            2 if !desk.late.is_empty() => {
                let i = dice.roll(desk.late.len());
                let (job, question) = desk.late.swap_remove(i);
                // Do not prepare a cancelled ticket in place of the active one.
                let answer = match question {
                    Question::Citation(_) => Answer::Citation(
                        Box::new(Err(crate::picker::refresh_failed(Language::English, None))),
                        vec![],
                    ),
                    _ => known::answer(&desk.engine, &mut desk.drawn, &question, None, &Cancellation::default()),
                };
                desk.input(Input::Answer {
                    job,
                    answer: Box::new(answer),
                });
                answered = true;
            }
            2..=5 if !desk.jobs.is_empty() => {
                let at = dice.roll(desk.jobs.len());
                desk.answer(at);
                answered = true;
            }
            // Late, lost and repeated receipts, for any order there was.
            7 if !desk.orders.is_empty() && dice.roll(2) == 0 => {
                let order = desk.orders[desk.orders.len() - 1 - dice.roll(desk.orders.len().min(3))].id;
                let outcome = match dice.roll(3) {
                    0 => Outcome::Unknown,
                    1 => Outcome::NotWritten(crate::picker::refresh_failed(Language::English, None)),
                    _ => {
                        arrived = sent
                            .get(&order)
                            .map(|(_, occurrences)| occurrences.clone())
                            .unwrap_or_default();
                        Outcome::Arrived
                    }
                };
                desk.input(Input::Receipt { order, outcome });
            }
            9 if dice.roll(3) == 0 => {
                grant = None;
                allowed = None;
                let mut front = desk.session.known.front.clone();
                front.pastes = !front.pastes;
                front.refusal = (!front.pastes).then_some(ibis_core::destination::CopyReason::TargetChanged);
                desk.input(Input::Front(front));
            }
            8 if dice.roll(4) == 0 => {
                grant = None;
                desk.input(Input::Press {
                    opening: 42,
                    screen: desk.last,
                    what: Press::Cite(Way::Main),
                });
            }
            6 if dice.roll(3) == 0 => desk.read(&library(&mut dice)),
            _ => {
                // Mostly the newest screen, sometimes an old one.
                let back = if dice.roll(4) == 0 { dice.roll(screens.len()) } else { 0 };
                let screen = screens[screens.len() - 1 - back].clone();
                let rows: Vec<_> = screen.shown.picks.iter().map(|pick| pick.row.id.clone()).collect();
                let token = dice.pick(&screen.citation).map(|cite| cite.token.clone());
                let press = match (dice.roll(16), dice.pick(&rows), token) {
                    (0..=2, ..) => Press::Move(dice.roll(7) as i32 - 3),
                    (3, Some(row), _) => Press::Choose(row.clone()),
                    (4, _, Some(token)) => Press::Remove(token),
                    (5, ..) => Press::Backspace,
                    (6, _, Some(Token::Added(occurrence))) => Press::Reorder(occurrence, dice.roll(3) as i32 - 1),
                    (7, ..) => Press::Undo,
                    (8, ..) => Press::Redo,
                    (9, _, Some(token)) => Press::OpenDetails(token),
                    (10, Some(_), _) => Press::CiteRow(dice.roll(rows.len()), Way::Main),
                    (11, ..) => Press::Cite(Way::Copy),
                    (12, ..) => Press::Cite(Way::Bibliography),
                    (13, ..) => Press::Cite(Way::Main),
                    (14, ..) => Press::Again(dice.roll(2) == 0),
                    _ => Press::Add,
                };
                took_out = matches!(
                    press,
                    Press::Remove(_) | Press::Backspace | Press::Undo | Press::Redo | Press::Again(false)
                );
                grant = match &press {
                    Press::Cite(_) => screen
                        .shown
                        .offer
                        .clone()
                        .filter(|offer| offer.arrives.is_some() || screen.writing),
                    Press::Again(true) => screen
                        .shown
                        .unknown
                        .and_then(|id| sent.get(&id).map(|(offer, _)| offer.clone())),
                    Press::CiteRow(at, _) => screen.shown.offer.clone().map(|mut offer| {
                        let pick = &screen.shown.picks[*at];
                        let mut work = view::Work::of(&pick.row);
                        if screen.shown.marked_typed {
                            work.details = offer.works.pop().unwrap().details;
                        }
                        if !offer.works.iter().any(|w| w.item == pick.row.id) {
                            if work.details.locator.is_none() {
                                work.proposed = pick.page.clone();
                            }
                            offer.works.push(work);
                        }
                        offer
                    }),
                    _ => None,
                };
                allowed = matches!(press, Press::Add | Press::OpenDetails(_))
                    .then(|| screen.shown.offer.clone())
                    .flatten();
                let brings_back = matches!(press, Press::Undo | Press::Redo);
                desk.press_on(screen.shown.number, press.clone());
                if brings_back {
                    assert_eq!(orders, desk.orders.len(), "undo or redo sent a citation");
                    screens.push(desk.screen());
                    text = desk.session.person.field.text().to_owned();
                    continue;
                }
            }
        }
        let place = format!("seed {seed}, step {step}");
        let now = desk.shelf();
        if !took_out {
            assert!(
                shelf.iter().all(|name| now.contains(name) || arrived.contains(name)),
                "{place}: a reference went by itself"
            );
        }
        if now.iter().any(|name| !shelf.contains(name)) {
            added += now.len() - shelf.len();
            let offer = allowed
                .take()
                .unwrap_or_else(|| panic!("{place}: something was added without a press"));
            let screen = desk.session.citation();
            let works: Vec<_> = offer.works.iter().map(|work| &work.item).collect();
            let got: Vec<_> = screen.iter().map(|cite| &cite.row.id).collect();
            assert_eq!(got, works, "{place}: not what the pressed screen offered");
        } else if answered && allowed.is_none() {
            assert_eq!(
                desk.session.person.field.text(),
                field,
                "{place}: an answer changed the search"
            );
        }
        if let Some(order) = desk.orders.get(orders) {
            let mut expected = grant
                .take()
                .unwrap_or_else(|| panic!("{place}: a citation went without a press"));
            // The press may have waited for the words alone, never for other works.
            if expected.arrives.is_none() {
                expected.arrives = desk.session.sent().and_then(|s| s.offer.arrives.clone());
            }
            assert_eq!(desk.session.sent().map(|s| &s.offer), Some(&expected), "{place}");
            assert!(desk.session.still_offered(order), "{place}");
            let prepared = desk
                .engine
                .citations()
                .prepared(crate::citations::SessionId::PICKER, &order.ticket, &order.content_hash)
                .unwrap();
            assert_eq!(
                prepared.items(),
                expected.works.iter().map(|work| work.item.clone()).collect::<Vec<_>>(),
                "{place}"
            );
            let result = prepared.result();
            assert!(result.copy_content(expected.works.len()).is_some(), "{place}");
            assert_eq!(
                desk.session.known.citation_now().unwrap().shown.text,
                result.text,
                "{place}"
            );
            assert_eq!(desk.orders.len(), orders + 1, "{place}: two at once");
            assert!(
                sent.insert(order.id, (expected, now)).is_none(),
                "{place}: one order went twice"
            );
        }
        text = desk.session.person.field.text().to_owned();
        if dice.roll(3) > 0 {
            screens.push(desk.screen());
        }
    }
    // With everything answered, the screen and a press agree.
    let settled = desk.settle();
    if let Some(offer) = settled.shown.offer.clone() {
        let after = desk.press(Press::Add);
        let got: Vec<_> = desk.session.citation().into_iter().map(|cite| cite.row.id).collect();
        assert_eq!(
            got,
            offer.works.into_iter().map(|work| work.item).collect::<Vec<_>>(),
            "seed {seed}"
        );
        assert_eq!(after.shown.added.len(), after.citation.len(), "seed {seed}");
    }
    added + sent.len()
}

#[test]
fn nothing_goes_wrong_in_random_sessions() {
    let added: usize = (1..=40).map(run).sum();
    assert!(added > 60, "the sessions hardly added anything: {added}");
}

/// An independent list of occurrences. Undo changes membership and order,
/// while a page belongs to its occurrence even after removal and restoration.
#[test]
fn edits_keep_each_occurrence_and_its_page() {
    let mut desk = Desk::new("@book{tide,title={Tide Tables},author={Vale, Ann},year={2024}}");
    let mut dice = Dice(0x771a);
    let mut names = Vec::new();
    let mut pages = HashMap::new();
    let mut undo = Vec::new();
    let mut redo = Vec::new();
    for step in 0..100 {
        let before = names.clone();
        let at = dice.roll(names.len().max(1));
        let mut edit = true;
        let press = match dice.roll(7) {
            0 if !undo.is_empty() => {
                edit = false;
                redo.push(before.clone());
                names = undo.pop().unwrap();
                Press::Undo
            }
            1 if !redo.is_empty() => {
                edit = false;
                undo.push(before.clone());
                names = redo.pop().unwrap();
                Press::Redo
            }
            _ if names.is_empty() => {
                let shown = desk.search("tide");
                assert_eq!(shown.citation.len(), 1);
                Press::Add
            }
            2 if at > 0 => {
                let id = names[at];
                names.swap(at, at - 1);
                Press::Reorder(id, -1)
            }
            3 | 4 => Press::Remove(Token::Added(names.remove(at))),
            5 if names.len() < 5 => Press::Repeat(names[at]),
            _ => {
                edit = false;
                let id = names[at];
                use ibis_core::contract::{Locator, LocatorTerm, picker::PickerDetailControl};
                let page = LocatorTerm::Page;
                let details = PickerDetails {
                    prefix: Some(format!("see {step}")),
                    locator: Some(Locator {
                        term: page,
                        value: (step + 1).to_string(),
                    }),
                    ..Default::default()
                };
                pages.insert(id, details.clone());
                desk.press(Press::OpenDetails(Token::Added(id)));
                desk.press(Press::ChangeDetails(
                    Token::Added(id),
                    PickerDetailControl::Prefix,
                    page,
                    details.clone(),
                ));
                desk.press(Press::ChangeDetails(
                    Token::Added(id),
                    PickerDetailControl::LocatorValue,
                    page,
                    details,
                ));
                Press::Escape
            }
        };
        let insert = matches!(press, Press::Add | Press::Repeat(_));
        let after = desk.press(press);
        if insert {
            let new = *after.shown.added.last().unwrap();
            assert!(pages.insert(new, PickerDetails::default()).is_none());
            names.push(new);
        }
        if edit {
            undo.push(before);
            redo.clear();
        }
        assert_eq!(after.shown.added, names, "step {step}");
        assert!(desk.orders.is_empty());
        for (cite, id) in after.citation.iter().zip(&names) {
            assert_eq!(cite.details, pages[id], "step {step}, occurrence {id}");
        }
    }
    let saved = desk.saved.clone().unwrap();
    desk.restart();
    desk.input(Input::Restore(saved));
    let restored = desk.settle();
    assert_eq!(restored.citation.len(), names.len());
    for (cite, id) in restored.citation.iter().zip(names) {
        assert_eq!(cite.details, pages[&id]);
    }
    assert!(desk.orders.is_empty());
}

#[test]
fn delayed_adds_never_take_an_unseen_passage_and_choosing_one_supplies_no_page() {
    let sentence = "Nesting gulls shelter from winter storms.";
    let query = "The gull nests were sheltered during the winter gales";
    let (_home, engine) = crate::picker::tests::indexed_birds(sentence);
    let request = serde_json::from_value(serde_json::json!({"query":"nesting gulls shelter"})).unwrap();
    let exact = engine.command_search(&request, &Cancellation::default()).unwrap();
    assert_eq!(exact.hits.len(), 1);
    assert!(exact.passage_query("nesting gulls shelter").is_none());
    let mut desk = Desk::new("@book{test,title={Invented}}");
    desk.engine = engine;
    desk.input(Input::Library(Some(known::Library { reading: 2 })));
    desk.settle();
    desk.type_only(query);
    desk.answer(0);
    let early = desk.screen();
    assert!(
        early.shown.picks.is_empty(),
        "rows {:?}, jobs {}",
        early.shown.picks.iter().map(|p| &p.row.title).collect::<Vec<_>>(),
        desk.jobs.len()
    );
    let result = desk.press(Press::QuickAdd);
    assert!(result.citation.is_empty());
    assert!(result.marked.is_none());
    assert!(desk.shelf().is_empty());
    let row = &result.shown.picks[0];
    assert!(row.passage.is_some());
    assert_eq!(row.row.sentence.as_ref().unwrap().words[0].text, sentence);
    assert!(desk.session.passage(result.shown.number, &row.row.id, query).is_some());
    let chosen = desk.press(Press::Choose(row.row.id.clone()));
    assert_eq!(chosen.citation.len(), 1);
    assert!(chosen.citation[0].details.locator.is_none());
    let staged = desk.press(Press::Add);
    assert_eq!(staged.citation.len(), 1);
    assert!(staged.citation[0].row.sentence.is_none());
    assert!(staged.citation[0].details.locator.is_none());
    assert!(desk.orders.is_empty());
}

/// What leaves the picker. Nothing here may come from a screen of an earlier search.
fn meant_for_its_search(out: &Out) -> Option<&'static str> {
    use ibis_core::contract::picking::PickerTask::*;
    Some(match out {
        Out::Read(..) => "read",
        Out::File(..) => "file",
        Out::One(_) => "copy",
        Out::Inspect(_) => "inspect",
        Out::Stage(..) => "stage",
        Out::SaveKeys(_) => "keys",
        Out::SaveEntry(_, None, ..) => "review",
        Out::Enable(_) => "online",
        Out::Task(Share { .. }) => "share",
        Out::Task(Open { .. }) => "open",
        Out::Task(UseOwnLibrary {}) => "own library",
        _ => return None,
    })
}

/// Presses whatever the drawn screens offer, the old ones too, in every kind of session.
#[test]
fn any_button_can_be_pressed_and_an_earlier_search_sends_nothing() {
    let entry: known::Entry = Arc::new(serde_json::json!({"id":"moon","type":"book","title":"A distant moon"}));
    let mut seen = std::collections::BTreeSet::new();
    for seed in 1..=20u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut desk = Desk::new(&library(&mut dice));
        desk.session.save_entry = dice.roll(4) > 0;
        desk.session.online = dice.roll(2) == 0;
        desk.session.can_choose_document = true;
        desk.session.copy_file = true;
        desk.session.share_file = true;
        desk.session.practice_words = (dice.roll(5) == 0).then(|| "quartz".into());
        let mut pool: Vec<(u64, u64, Press)> = Vec::new();
        for step in 0..80 {
            if dice.roll(4) == 0 {
                let text = [
                    "",
                    "quartz",
                    "tide",
                    "salt, p. 4",
                    "10.5555/moon",
                    "https://example.org/a",
                    "a distant moon",
                ][dice.roll(7)];
                desk.type_only(text);
                desk.settle();
                if text == "a distant moon" {
                    desk.session.offer_lookup(entry.clone());
                }
            }
            let typing = desk.session.person.field.number();
            let scene = desk.session.scene(None, false, "APA", &[]);
            let drawn = desk.session.screens.iter().find(|s| s.number == scene.number).unwrap();
            pool.extend(drawn.bindings.iter().map(|b| (scene.number, typing, b.2.clone())));
            // Mostly what is on the screen now.
            let from = if dice.roll(3) == 0 {
                0
            } else {
                pool.len().saturating_sub(drawn.bindings.len())
            };
            let Some((screen, drawn_for, what)) = pool.get(from + dice.roll((pool.len() - from).max(1))).cloned()
            else {
                continue;
            };
            let outs = desk.session.step(Input::Press {
                opening: 1,
                screen,
                what,
            });
            for out in outs {
                if let Some(name) = meant_for_its_search(&out) {
                    assert_eq!(
                        drawn_for, typing,
                        "seed {seed}, step {step}: {name} came from an earlier search"
                    );
                    seen.insert(name);
                }
                match out {
                    Out::Start(job, question) if !matches!(question, Question::Lookup(..)) => {
                        desk.jobs.push((job, question))
                    }
                    Out::Stop(job) => desk.jobs.retain(|(running, _)| *running != job),
                    Out::Deliver(order) => desk.input(Input::Receipt {
                        order: order.id,
                        outcome: Outcome::Arrived,
                    }),
                    _ => (),
                }
            }
            desk.settle();
        }
    }
    assert!(seen.len() >= 6, "only {seen:?}");
}
