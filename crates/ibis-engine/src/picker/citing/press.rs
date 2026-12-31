//! What one press does. A press that belongs to what is open, such as a question, is
//! settled first. What changes or hands over the citation is in [`composing`].
use super::*;

impl Session {
    pub(super) fn press(&mut self, screen: &Shown, press: Press, out: &mut Vec<Out>) {
        let Some(press) = self.settle(screen, press, out) else {
            return;
        };
        match press {
            Press::Excerpt(excerpt) => self.excerpt(excerpt),
            Press::Replace(id) => self.replace(screen, id, out),
            Press::Repeat(id) => self.repeat(screen, id, out),
            Press::Read(at) => self.open_reader(screen, at, out),
            Press::One(request) => {
                if self.unchanged(screen) && self.settled() {
                    out.push(Out::One(request));
                }
            }
            Press::File(target, action) => self.file(screen, target, action, out),
            Press::Paper(item, cite) => out.push(Out::Paper(item, cite)),
            Press::HidePeek => self.alongside = false,
            Press::Fact(fact) => {
                if self.unchanged(screen) && self.person.field.is_empty() {
                    self.fact = Some(fact);
                }
            }
            Press::Initial(text) => {
                if self.person.field.number() == 0 && self.person.field.is_empty() && self.person.draft.is_empty() {
                    self.person.field.retype(&text, 0, self.language);
                    out.push(Out::SetField { text, replaces: 0 });
                }
            }
            Press::ScreenFix(fix) => self.screen_fix(fix, out),
            Press::Selection(text) => {
                if self.unchanged(screen) && self.person.field.is_empty() {
                    self.selection = Some(text);
                }
            }
            Press::StageSelection(rows) => self.stage_selection(screen, rows, out),
            Press::Share(works) => {
                if self.unchanged(screen)
                    && screen.added == self.person.draft.order()
                    && self.staged_for_share(screen).as_ref() == Some(&works)
                {
                    out.push(Out::Task(PickerTask::Share { works }));
                }
            }
            Press::UseOwnLibrary => {
                if self.practice_words.is_some()
                    && self.unchanged(screen)
                    && screen.added == self.person.draft.order()
                    && self.sent().is_none()
                {
                    out.push(Out::Task(PickerTask::UseOwnLibrary {}));
                }
            }
            Press::OpenIdentifier(uri) => {
                if self.unchanged(screen)
                    && (matches!(self.hint(), Some(known::Hint::Identifier(link)) if link == &uri)
                        || self.typed_link().as_ref() == Some(&uri))
                {
                    out.push(Out::Task(PickerTask::Open { uri, page: None }));
                }
            }
            Press::Stage(fact, item, cite) => self.stage(screen, fact, item, cite, out),
            Press::Scope(text) => self.scope(screen, text, out),
            Press::Search(text) => {
                let replaces = self.person.field.number();
                if screen.typing == replaces && self.selection.as_ref() == Some(&text) {
                    self.selection = None;
                    self.fact = None;
                    self.person.field.retype(&text, replaces, self.language);
                    out.push(Out::SetField { text, replaces });
                }
            }
            Press::Inspect(offer) => {
                if self.unchanged(screen) && self.suggested_document() == Some(&offer) {
                    self.manuscript = None;
                    out.push(Out::Inspect(offer));
                }
            }
            Press::DismissNotice => {
                self.library_undo = None;
                self.entry_undo = None;
                self.feedback.push(self.say("palette-dismissed"));
            }
            Press::DismissClue => {
                self.manuscript = None;
                self.selection = None;
                self.fact = None;
            }
            Press::CheckPdf(_) | Press::Lookup(..) => {
                let failed = |query| self.known.results(query).is_some_and(|results| results.is_err());
                if self.save_entry
                    && self.lookup.as_ref().is_none_or(failed)
                    && self.unchanged(screen)
                    && self.disclosure(&press).is_some()
                {
                    if self.online {
                        self.enabled(press, out);
                    } else {
                        self.enable = Some((press, screen.number));
                    }
                }
            }
            Press::SaveKeys(token) => {
                if self.unchanged(screen) && self.key_offer() == Some(token) {
                    out.push(Out::SaveKeys(self.known.keys.clone()));
                }
            }
            Press::ReviewPdf(pdf) => {
                if self.save_entry
                    && self.person.field.is_empty()
                    && self.unchanged(screen)
                    && matches!(self.hint(), Some(known::Hint::NewPdf(now)) if *now == pdf)
                {
                    out.push(Out::SaveEntry(pdf.record.clone(), None, Some(pdf), false, None));
                }
            }
            Press::UseHit(record) => {
                if self.unchanged(screen)
                    && self.person.draft.is_empty()
                    && self.sent().is_none()
                    && self
                        .hits()
                        .is_some_and(|hits| hits.iter().any(|h| h.record == record && h.lookup.is_some()))
                {
                    self.unsaved_hit = Some(record);
                }
            }
            Press::Existing(record) => self.add_held(screen, record, out),
            Press::CheckOnline(id, value) => {
                if self.online && self.unchanged(screen) && self.online_target(screen, id).as_ref() == Some(&value) {
                    if id == PickerActionId::SaveArchiveLink {
                        self.publish = Some((value, screen.number));
                    } else {
                        self.fact = Some(known::Fact::Online(id, value, screen.number));
                    }
                }
            }
            Press::Link(uri) => {
                if self.unchanged(screen) && crate::online::public_link(&uri).is_some() {
                    out.push(Out::Task(PickerTask::Open { uri, page: None }));
                }
            }
            Press::Placeholder(mark, front) => {
                if self.unchanged(screen) {
                    self.send_placeholder(mark, *front, out);
                }
            }
            Press::Word(command, format, front) => self.word(command, format, &front, out),
            Press::CopyReport(text) => {
                if matches!(self.hint(), Some(known::Hint::Report(report, _)) if *report == text) {
                    out.push(Out::Task(PickerTask::Copy {
                        text,
                        html: None,
                        rtf: None,
                    }));
                }
            }
            Press::OpenPdf(uri) => {
                if self.unchanged(screen)
                    && self
                        .hits()
                        .is_some_and(|hits| hits.iter().any(|h| h.pdf.as_ref() == Some(&uri)))
                {
                    out.push(Out::Task(PickerTask::Open { uri, page: None }));
                }
            }
            Press::Review(record) => self.review(screen, record, out),
            // Only what is open takes these, and it had them already.
            Press::Part(_)
            | Press::Enable(_)
            | Press::Publish(..)
            | Press::Confirm(_)
            | Press::ChooseBib(_)
            | Press::SaveAndCite(..)
            | Press::Cancel
            | Press::Rejected
            | Press::Explain(_) => (),
            Press::SendList(draft, front, format) => self.send_list(screen, &draft, &front, &format, out),
            Press::Open(item, cite, page) => out.push(Out::Open(item, cite, page)),
            Press::Reopen(draft) => self.reopen(screen, &draft, out),
            Press::StartOver => self.start_over(screen, out),
            Press::Formats(query) => out.push(Out::Formats(query)),
            Press::Commands => self.menu = Some(Menu::Commands(String::new(), None)),
            Press::Filter(query) => self.filter(query, out),
            Press::Mark(id) => self.mark(id),
            Press::ResizeText(from, to) => out.push(Out::ResizeText(from, to)),
            Press::ChangeFormat(request) => out.push(Out::ChangeFormat(request)),
            Press::Command(id) => (commands::command(id).run)(self, out),
            Press::Add | Press::Cite(_) => self.take(screen, press, out),
            Press::QuickAdd if self.unchanged(screen) && screen.offer.is_some() => self.take(screen, Press::Add, out),
            Press::QuickAdd => {
                let offer = screen.offer.clone().filter(|_| screen.spent == self.known.spent);
                self.held = Some(Held { press, offer });
            }
            Press::Permission(permission) => out.push(Out::Task(PickerTask::Permission { permission })),
            Press::Recover(action) => out.push(Out::Recover(action)),
            Press::RetrySave => {
                if self.unsaved {
                    self.save(out);
                }
            }
            Press::AddRow(at) => self.add_row(screen, at, out),
            Press::AcceptRecord(id, print) => {
                if let Some(Standing::Changed(row)) = self.known.standing_of(id)
                    && row.cite == print
                    && self.person.draft.accept(id, &row.clone())
                {
                    self.save(out);
                }
            }
            Press::Escape => self.escape(screen, out),
            Press::Focus(token) => {
                if self.unchanged(screen) && self.citation().iter().any(|c| c.token == token) {
                    self.person.focus = Some(token);
                }
            }
            Press::OpenDetails(token) => self.ask_details(screen, token),
            Press::FinishDetails(token) => self.finish_details(screen, &token, out),
            Press::ChangeDetails(token, control, kind, details) => {
                self.change_details(token, control, kind, details, out)
            }
            Press::CiteRow(at, way) => self.cite_other(screen, at, way, out),
            Press::Again(again) => self.settle_unknown(again, screen, out),
            Press::Move(steps) => self.move_by(screen, steps),
            Press::Choose(item) => {
                if let Some(at) = screen.picks.iter().position(|pick| pick.row.id == item) {
                    self.choose(screen, at);
                }
            }
            Press::Remove(token) => match token {
                Token::Added(occurrence) => self.remove_added(occurrence, screen.number, out),
                Token::Typed(work) => self.person.field.remove(&work.item, screen.typing),
            },
            Press::Backspace => {
                if self.person.field.is_empty()
                    && let Some(Token::Added(occurrence)) = screen.tokens.last()
                {
                    self.remove_added(*occurrence, screen.number, out);
                }
            }
            Press::Reorder(occurrence, steps) => {
                if self.same_draft(screen)
                    && let Some(order) = screen.moved(occurrence, steps)
                {
                    self.person.focus = Some(Token::Added(occurrence));
                    self.edit(
                        Edit::Order {
                            after: self.last_order,
                            order,
                            keep: true,
                        },
                        out,
                    );
                }
            }
            Press::KeepOrder(keep) => {
                if self.same_draft(screen) {
                    self.edit(
                        Edit::Order {
                            after: self.last_order,
                            order: screen.added.clone(),
                            keep,
                        },
                        out,
                    );
                }
            }
            Press::Style(style) => self.style(style, out),
            Press::Undo => self.undo(false, out),
            Press::Redo => self.undo(true, out),
            Press::Sort(sort) => self.person.sort = sort,
            Press::ClearSearch => {
                if self.unchanged(screen) {
                    self.clear_search(out);
                    self.feedback.push(self.say("palette-cleared"));
                }
            }
        }
    }

    /// Closes every question and answer that belongs to one search.
    pub(super) fn close(&mut self) {
        self.enable = None;
        self.publish = None;
        self.excerpt = None;
        self.reading = None;
        self.read_file = None;
        self.paper = None;
        self.unsaved_hit = None;
        self.lookup = None;
        self.review = None;
    }

    /// Whether the search is as it was on this screen.
    pub(super) fn unchanged(&self, screen: &Shown) -> bool {
        screen.typing == self.person.field.number()
    }

    /// Whole-draft actions belong to the search and shelf that offered them.
    pub(super) fn same_draft(&self, screen: &Shown) -> bool {
        self.unchanged(screen)
            && screen.spent == self.known.spent
            && screen.added == self.person.draft.order()
            && screen.offer.as_ref().is_none_or(|offer| {
                offer.keep_order == self.person.draft.keep_order && offer.style.as_deref() == self.held_style()
            })
    }

    /// Whether Add would still do what this screen says.
    pub(super) fn add_stands(&self, screen: &Shown) -> bool {
        screen.offer.as_ref().is_some_and(|o| self.stands(&Press::Add, o))
    }

    /// Whether the last citation is known to have arrived or not.
    pub(super) fn settled(&self) -> bool {
        self.sent().is_none() && self.unknown().is_none()
    }

    pub(super) fn say(&self, text: &str) -> String {
        crate::catalogue::say(self.language, text, &[])
    }

    pub(super) fn choose(&mut self, screen: &Shown, at: usize) {
        let from = Some((screen.number, at));
        self.person.field.choose(&screen.picks[at], &screen.words, from);
    }

    /// What Ibis found out about the fact on this screen.
    pub(super) fn hint(&self) -> Option<&known::Hint> {
        self.known.hint(self.fact.as_ref()?, self.language)
    }

    /// The works the lookup found.
    pub(super) fn hits(&self) -> Option<&Vec<known::Hit>> {
        self.lookup.as_ref().and_then(|q| self.known.results(q)?.as_ref().ok())
    }

    /// Answers or closes what is open. None when that is all the press did.
    fn settle(&mut self, screen: &Shown, press: Press, out: &mut Vec<Out>) -> Option<Press> {
        if let Press::Explain(why) = press {
            self.notice = Some(why);
            return None;
        }
        if matches!(press, Press::Cancel | Press::Rejected) {
            return None;
        }
        if matches!(press, Press::Move(_) | Press::Choose(_)) {
            self.person.focus = None;
        }
        if !matches!(press, Press::Cite(_) | Press::Again(_) | Press::Focus(_)) {
            self.excerpt = None;
        }
        if let Some((request, question)) = self.enable.take() {
            if self.unchanged(screen)
                && self.save_entry
                && !self.online
                && press == Press::Enable(question)
                && self.disclosure(&request).is_some()
            {
                out.push(Out::Enable(Box::new(request)));
            }
            return None;
        }
        if let Some((url, question)) = self.publish.take() {
            if press == Press::Publish(url.clone(), question) && self.online && self.unchanged(screen) {
                self.fact = Some(known::Fact::Online(PickerActionId::SaveArchiveLink, url, screen.number));
            }
            return None;
        }
        if self.reading.is_some() {
            if let Press::Part(at) = press {
                if let Some((_, _, current)) = &mut self.read_file {
                    *current = at;
                }
                return None;
            }
            self.reading = None;
            self.read_file = None;
            if !matches!(press, Press::File(..)) {
                return None;
            }
        }
        if let Some((row, _)) = &self.paper
            && !matches!(&press, Press::One(request) if request.kind == copies::Kind::Key
                && request.item == row.id && request.cite == row.cite)
        {
            self.paper = None;
            return None;
        }
        if let Press::ChooseBib(token) = &press {
            if self
                .review
                .as_ref()
                .is_some_and(|review| review.preview.changes.confirm == *token)
            {
                out.push(Out::Task(PickerTask::ChooseFile {
                    title: self.say("picker-online-choose-bibtex"),
                    extensions: vec!["bib".into()],
                }));
            }
            return None;
        }
        if let Some(Review {
            record,
            preview,
            pdf,
            file,
        }) = self.review.take()
        {
            let (token, send) = match press {
                Press::Confirm(token) => (token, false),
                Press::SaveAndCite(token, front, format)
                    if *front == self.known.front
                        && self.current_style() == Some(&format)
                        && self.unchanged(screen)
                        && self.sent().is_none()
                        && self.person.draft.is_empty()
                        && self.lookup.is_some() =>
                {
                    (token, true)
                }
                _ => return None,
            };
            if token == preview.changes.confirm {
                if pdf.is_some() {
                    self.fact = None;
                }
                out.push(Out::SaveEntry(record, Some(token), pdf, send, file));
            }
            return None;
        }
        // Pinning changes the list, not the format or the filter we are browsing.
        if matches!(&press, Press::ChangeFormat(request) if matches!(**request, PickerChangeFormatRequest::Pin { .. }))
        {
            return Some(press);
        }
        if !matches!(
            press,
            Press::Filter(_)
                | Press::Mark(_)
                // What the shell reads by itself, late, is not the person leaving the commands.
                | Press::Initial(_)
                | Press::Fact(known::Fact::Browser(_) | known::Fact::Page(_))
                | Press::Command(PickerActionId::KeyboardHelp)
        ) && let Some(open) = self.menu.take()
            // The key that opened the commands closes them, and the search is as it was.
            && (press == Press::Escape || press == Press::Commands && matches!(open, Menu::Commands(..)))
        {
            return None;
        }
        // Each search answer owns one shared list of picks. The previous
        // list stays visible while newer words or a new part are read.
        if matches!(
            press,
            Press::Move(_) | Press::Choose(_) | Press::AddRow(_) | Press::CiteRow(..)
        ) && !self
            .known
            .rows_now(&self.person)
            .is_some_and(|rows| Arc::ptr_eq(&rows.picks, &screen.picks))
        {
            return None;
        }
        Some(press)
    }

    pub(super) fn open_reader(&mut self, screen: &Shown, at: usize, out: &mut Vec<Out>) {
        if !self.unchanged(screen) || self.known.front.pane || self.known.front.editor {
            return;
        }
        let Some(pick) = screen.picks.get(at) else { return };
        let Some(rows) = self.known.rows_now(&self.person) else {
            return;
        };
        if !rows
            .picks
            .iter()
            .any(|p| view::Work::of(&p.row) == view::Work::of(&pick.row))
        {
            return;
        }
        let cites = self.citation();
        let mut matches = cites.iter().filter(|c| c.row.id == pick.row.id);
        let printed = match (matches.next(), matches.next()) {
            (Some(c), None) => c
                .details
                .locator
                .as_ref()
                .filter(|l| l.term == LocatorTerm::Page)
                .map(|l| l.value.clone()),
            _ => None,
        };
        let words = (printed.is_none() && pick.row.sentence.is_some()).then(|| screen.words.clone());
        out.push(Out::Read(pick.row.id.clone(), pick.row.cite.clone(), printed, words));
    }

    pub(super) fn file(
        &mut self,
        screen: &Shown,
        target: Arc<files::Target>,
        action: files::Action,
        out: &mut Vec<Out>,
    ) {
        if self.unchanged(screen)
            && self.known.library == Some(target.library)
            && !self.known.front.pane
            && !self.known.front.editor
            && self.settled()
        {
            out.push(Out::File(target, action));
        }
    }

    pub(super) fn stage(
        &mut self,
        screen: &Shown,
        fact: known::Fact,
        item: ItemRef,
        cite: Fingerprint,
        out: &mut Vec<Out>,
    ) {
        if self.unchanged(screen)
            && self.fact.as_ref() == Some(&fact)
            && self
                .known
                .clue(&fact, self.language)
                .is_some_and(|r| r.id == item && r.cite == cite)
        {
            self.fact = None;
            out.push(Out::Stage(fact, item, cite));
        }
    }

    pub(super) fn word(&mut self, command: PickerActionId, format: Option<String>, front: &Front, out: &mut Vec<Out>) {
        if self.known.front == *front && self.word_format(command) == Some(format.clone()) {
            out.push(Out::Task(PickerTask::Word {
                change: self.word_undo.take_if(|_| command == PickerActionId::Undo),
                command,
                format,
            }));
        }
    }

    pub(super) fn review(&mut self, screen: &Shown, record: known::Entry, out: &mut Vec<Out>) {
        if self.save_entry
            && self.unchanged(screen)
            && (self.known.rows_now(&self.person).and_then(|r| r.entry.as_ref()) == Some(&record)
                || self
                    .hits()
                    .is_some_and(|hits| hits.iter().any(|h| h.held.is_none() && h.record == record)))
        {
            out.push(Out::SaveEntry(record, None, None, false, None));
        }
    }

    pub(super) fn scope(&mut self, screen: &Shown, text: String, out: &mut Vec<Out>) {
        let replaces = self.person.field.number();
        if screen.typing == replaces
            && self.known.rows_now(&self.person).is_some_and(|rows| {
                rows.filters.iter().chain(&rows.scopes).any(|(_, q)| *q == text)
                    || rows.hidden.as_ref().is_some_and(|h| h.query == text)
            })
        {
            self.person.field.retype(&text, replaces, self.language);
            self.lookup = None;
            self.unsaved_hit = None;
            out.push(Out::SetField { text, replaces });
        }
    }

    pub(super) fn filter(&mut self, query: String, out: &mut Vec<Out>) {
        match &mut self.menu {
            Some(Menu::Commands(filter, marked) | Menu::Files(_, filter, marked)) => {
                *filter = query;
                *marked = None;
            }
            Some(Menu::Formats(..)) => out.push(Out::Formats(query)),
            None => (),
        }
    }

    pub(super) fn mark(&mut self, id: String) {
        if let Some(Menu::Commands(_, marked) | Menu::Files(_, _, marked)) = &mut self.menu {
            *marked = Some(id.clone());
        }
        if let Some(Menu::Formats(menu, _, control)) = &mut self.menu {
            if let Some(style) = id.strip_prefix("style-") {
                menu.preferred_selection = Some(style.to_owned());
                *control = None;
            } else {
                *control = Some(id);
            }
        }
    }

    pub(super) fn escape(&mut self, screen: &Shown, out: &mut Vec<Out>) {
        if self.unsaved_hit.take().is_some() || self.panel.take().is_some() {
            return;
        }
        if self.sent().is_some() || screen.spent != self.known.spent {
            self.notice = Some(self.say("picker-delivery-too-late"));
        } else if self.unchanged(screen) {
            self.clear_search(out);
        }
    }

    pub(super) fn move_by(&mut self, screen: &Shown, steps: i32) {
        let now = self.person.field.chosen_on(screen.number).or(screen.marked);
        if let Some(last) = screen.picks.len().checked_sub(1) {
            let to = match now {
                Some(at) => at.saturating_add_signed(steps as isize).min(last),
                None if steps < 0 => last,
                None => (steps.unsigned_abs() as usize).saturating_sub(1).min(last),
            };
            self.choose(screen, to);
        }
    }
}
