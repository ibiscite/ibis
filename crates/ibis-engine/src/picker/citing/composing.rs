//! Presses that change or hand over the citation.
use super::*;

impl Session {
    pub(super) fn excerpt(&mut self, excerpt: Option<Arc<Excerpt>>) {
        if let Some(passage) = &excerpt
            && let Some(page) = passage.printed.as_deref()
            && self.citation().iter().any(|c| {
                c.row.id == passage.item
                    && !c.page_proposed
                    && c.details.locator.is_some()
                    && c.details.locator != crate::picker::page_locator(page)
            })
        {
            self.notice = Some(self.say("word-pane-already-added"));
            return;
        }
        self.excerpt = excerpt;
        if self.excerpt.is_none() {
            self.notice = Some(self.say("word-pane-passage-moved"));
        }
    }

    /// Puts one more work at the end of the citation.
    pub(super) fn insert(&mut self, row: PickerRow, details: &PickerDetails, out: &mut Vec<Out>) {
        let item = self.person.draft.new_item(row, details);
        self.edit(Edit::Insert(vec![(self.person.draft.items.len(), item)]), out);
    }

    pub(super) fn replace(&mut self, screen: &Shown, id: u64, out: &mut Vec<Out>) {
        if self.correction.is_none()
            || screen.spent != self.known.spent
            || self.sent().is_some()
            || !self.add_stands(screen)
        {
            return;
        }
        let Some(at) = self.person.draft.items.iter().position(|item| item.occurrence == id) else {
            return;
        };
        let mut typed = self.citation().into_iter().filter(|c| c.occurrence().is_none());
        let (Some(mut new), None) = (typed.next(), typed.next()) else {
            return;
        };
        let old = &self.person.draft.items[at].kept;
        new.replacing(self, &old.item, old.details.clone());
        let item = self.person.draft.new_item(new.row, &new.details);
        self.edit(Edit::Replace(vec![id], Box::new(Edit::Insert(vec![(at, item)]))), out);
        self.clear_search(out);
    }

    pub(super) fn repeat(&mut self, screen: &Shown, id: u64, out: &mut Vec<Out>) {
        if screen.added.contains(&id)
            && self.add_stands(screen)
            && let Some(mut item) = self.person.draft.items.iter().find(|i| i.occurrence == id).cloned()
        {
            item.occurrence = self.person.draft.next_occurrence();
            let reading = self.reading();
            let typed = reading.count == 1
                && self.unchanged(screen)
                && screen
                    .marked
                    .is_some_and(|at| screen.picks[at].row.id == item.kept.item);
            item.kept.details = reading.first.filter(|_| typed).unwrap_or_default();
            item.kept.page_proposed = false;
            self.edit(Edit::Insert(vec![(self.person.draft.items.len(), item)]), out);
            if typed {
                self.clear_search(out);
            }
        }
    }

    pub(super) fn add_held(&mut self, screen: &Shown, record: known::Entry, out: &mut Vec<Out>) {
        if self.unsaved_row().is_none()
            && self.unchanged(screen)
            && let Some(row) = self
                .hits()
                .and_then(|hits| hits.iter().find(|h| h.record == record)?.held.as_ref())
                .cloned()
            && !self.person.draft.items.iter().any(|i| i.kept.item == row.id)
        {
            self.insert(row, &Default::default(), out);
            self.lookup = None;
            self.clear_search(out);
        }
    }

    pub(super) fn send_list(
        &mut self,
        screen: &Shown,
        draft: &Arc<PickerDraft>,
        front: &Front,
        format: &str,
        out: &mut Vec<Out>,
    ) {
        if self.can_send_list()
            && self.list.as_ref() == Some(draft)
            && self.current_style() == Some(format)
            && self.known.front == *front
            && self.unchanged(screen)
        {
            let mut prepared = (**draft).clone();
            if format_for_list(format) == Some(true) {
                prepared.held = Some("bibtex".into());
            } else {
                for kept in &mut prepared.items {
                    kept.details.form = Some(CitationForm::BibliographyOnly);
                }
            }
            self.prepare(prepared, out);
        }
    }

    pub(super) fn reopen(&mut self, screen: &Shown, draft: &Arc<PickerDraft>, out: &mut Vec<Out>) {
        let empty = self.person.draft.is_empty() && self.person.field.is_empty();
        let replace = self.last.as_ref() == Some(draft)
            && self.sent().is_none()
            && screen.added == self.person.draft.order()
            && self.add_stands(screen)
            && !self.reading().conflict;
        if (empty || replace)
            && self.unchanged(screen)
            && self.correction.is_none()
            && self.refused.is_none()
            && (self.last.as_ref() == Some(draft)
                || self.list.as_ref() == Some(draft)
                || self.repeats.iter().any(|(_, present)| present == draft))
        {
            // Materialize what would be discarded so one Undo brings it
            // back, including the page or signal supplied by the search.
            if !empty && !self.person.field.is_empty() {
                self.add(out);
                if !self.person.field.is_empty() {
                    return;
                }
            }
            let mut edit = self.person.draft.insert(draft.items.iter().cloned());
            if !self.person.draft.is_empty() {
                edit = Edit::Replace(self.person.draft.order(), Box::new(edit));
            }
            self.edit(
                Edit::Recall(Some(Box::new(edit)), draft.keep_order, draft.held.clone()),
                out,
            );
        }
    }

    pub(super) fn start_over(&mut self, screen: &Shown, out: &mut Vec<Out>) {
        if !self.same_draft(screen) {
            return;
        }
        self.feedback.push(self.say("palette-started-over"));
        for cite in self.citation() {
            if let Some(id) = cite.occurrence() {
                self.person.draft.set_typed(id, &cite);
            }
        }
        let take = (!screen.added.is_empty()).then(|| Box::new(Edit::Take(screen.added.clone())));
        self.edit(Edit::Recall(take, false, None), out);
        self.clear_search(out);
    }

    pub(super) fn add_row(&mut self, screen: &Shown, at: usize, out: &mut Vec<Out>) {
        if let Some(pick) = screen.picks.get(at)
            && screen.spent == self.known.spent
            && screen.offer.as_ref().map_or_else(
                || screen.tokens.is_empty() && self.citation().is_empty(),
                |offer| self.stands(&Press::Add, offer),
            )
            && self.unchanged(screen)
            && !self.known.searching(&self.person, self.language)
            && self.person.draft.order() == screen.added
        {
            self.choose(screen, at);
            if self.offer().is_some() && self.citation().iter().any(|cite| cite.row.id == pick.row.id) {
                self.add(out);
            }
        }
    }

    pub(super) fn ask_details(&mut self, screen: &Shown, token: Token) {
        if self.unsaved_row().is_some() || !self.unchanged(screen) {
            return;
        }
        if screen.offer.is_none() && matches!(token, Token::Typed(_)) && screen.target.as_ref() == Some(&token) {
            // Only open an editor. Add and Return still need their own offer.
            self.held = Some(Held {
                press: Press::OpenDetails(token),
                offer: None,
            });
        } else if self.citation().iter().any(|c| c.token == token)
            && (matches!(token, Token::Added(_)) || self.add_stands(screen))
        {
            self.open_details(token);
        }
    }

    pub(super) fn finish_details(&mut self, screen: &Shown, token: &Token, out: &mut Vec<Out>) {
        if self.panel.as_ref() == Some(token) && self.unchanged(screen) {
            if matches!(token, Token::Typed(_)) {
                if !self.add_stands(screen) || self.reading().conflict {
                    return;
                }
                self.add(out);
            }
            self.panel = None;
        }
    }

    pub(super) fn change_details(
        &mut self,
        token: Token,
        control: PickerDetailControl,
        kind: LocatorTerm,
        details: PickerDetails,
        out: &mut Vec<Out>,
    ) {
        use PickerDetailControl::*;
        if self.panel.as_ref() != Some(&token) {
            return;
        }
        let Some(cite) = self.citation().into_iter().find(|c| c.token == token) else {
            return;
        };
        let mut changed = cite.details;
        match control {
            LocatorKind => {
                self.kind = Some(kind);
                if let Some(l) = &mut changed.locator {
                    l.term = kind;
                }
            }
            LocatorValue => {
                changed.locator = details.locator;
                if let Some(l) = &mut changed.locator {
                    l.term = self.kind.unwrap_or(kind);
                }
            }
            Prefix => changed.prefix = details.prefix,
            Suffix => changed.suffix = details.suffix,
            ShowAs => changed.form = details.form,
        }
        match token {
            Token::Added(id) => {
                self.person.field.edited(id);
                if self.person.draft.set_details(id, changed) {
                    self.save(out);
                }
            }
            Token::Typed(_) => self.person.proposal = Some((token, crate::picker::details::tidy(changed))),
        }
    }

    pub(super) fn cite_other(&mut self, screen: &Shown, at: usize, way: Way, out: &mut Vec<Out>) {
        if screen.spent == self.known.spent
            && self.unchanged(screen)
            && self.sent().is_none()
            && at < screen.picks.len()
            && screen
                .offer
                .as_ref()
                .is_some_and(|shown| self.stands(&Press::Cite(way), shown))
        {
            self.cite_row(screen, at, way, out);
        }
    }

    pub(super) fn style(&mut self, style: Option<String>, out: &mut Vec<Out>) {
        if !self.fixed_style {
            self.edit(
                Edit::Style {
                    after: self.last_order,
                    style,
                },
                out,
            )
        } else if self.restyles()
            && let Some(style) = style
            && crate::outputs::find(&style).is_some_and(|f| matches!(f.output, OutputSpec::Csl { .. }))
        {
            out.push(Out::Task(PickerTask::Word {
                change: None,
                command: PickerActionId::WordRestyle,
                format: Some(style),
            }));
        }
    }

    /// Takes the last change back, or makes the one taken back again.
    pub(super) fn undo(&mut self, redo: bool, out: &mut Vec<Out>) {
        let person = &mut self.person;
        let (from, to, said) = match redo {
            false => (&mut person.undo, &mut person.redo, "claim-draft-undo"),
            true => (&mut person.redo, &mut person.undo, "claim-draft-redo"),
        };
        if let Some(edit) = from.pop()
            && let Some(back) = person.draft.apply(edit)
        {
            to.push(back);
            self.feedback.push(self.say(said));
            self.save(out);
        }
    }
}
