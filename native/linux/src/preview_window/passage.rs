use super::*;

#[derive(Default)]
pub(super) struct Passage {
    pub turn: u64,
    state: State,
    waiting: Option<Intent>,
}

#[derive(Default)]
enum State {
    #[default]
    Clear,
    Choosing(u32, Option<PreviewPoint>),
    Clearing,
    Reading(PreviewPoint, PreviewPoint, PreviewSelectionMode, Option<String>),
    Read(PreviewPoint, PreviewPoint, Selection),
    Refused(String),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    Bar,
    Selection,
    SaveAs,
}

pub(super) struct Intent {
    pub params: PreviewActRequest,
    pub save: bool,
}

impl Intent {
    /// Extraction can outlast a page turn. The selection ID names the quotation,
    /// while the page identifies the field that will answer a printed-page prompt.
    pub fn at_page(mut self, page: u32) -> Self {
        if self.params.selection.is_some()
            && matches!(self.params.action, Action::CopyWithCitation | Action::CiteSelection)
            && self.params.page != Some(page)
        {
            self.params.page = Some(page);
            self.params.pages = None;
        }
        self
    }
}

pub(super) enum Outcome {
    Wait,
    Say(String),
    Run(Intent),
}

impl Passage {
    pub fn current(&self, turn: u64) -> bool {
        self.turn == turn
    }

    pub fn value(&self) -> Option<&Selection> {
        match &self.state {
            State::Read(_, _, value) => Some(value),
            _ => None,
        }
    }

    pub fn relabel(&mut self, pages: String) {
        if let State::Read(_, _, value) = &mut self.state {
            value.pages = pages;
        }
    }

    pub fn dragging(&self) -> Option<u32> {
        match self.state {
            State::Choosing(page, _) => Some(page),
            _ => None,
        }
    }

    pub fn on_page(&self, page: u32) -> bool {
        match self.state {
            State::Reading(a, b, ..) | State::Read(a, b, _) => {
                (a.page.min(b.page)..=a.page.max(b.page)).contains(&page)
            }
            State::Choosing(start, _) => start == page,
            _ => false,
        }
    }

    pub fn pending(&self) -> bool {
        matches!(self.state, State::Choosing(..) | State::Reading(..))
    }

    pub fn blocked(&self) -> bool {
        self.pending() || matches!(self.state, State::Clearing | State::Refused(_))
    }

    pub fn allows(&self, command: &Command, citable: bool) -> bool {
        (citable || !command.cites)
            && match command.needs {
                Needs::Page | Needs::Zotero | Needs::Picker => true,
                Needs::Selection => self.pending() || self.value().is_some(),
                Needs::Text => self.pending() || self.value().is_some_and(|s| !s.text.trim().is_empty()),
            }
    }

    pub fn reset(&mut self) {
        self.turn += 1;
        self.state = State::Clear;
        self.waiting = None;
    }

    pub fn begin(&mut self, page: u32) -> u64 {
        let anchor = match self.state {
            State::Reading(from, ..) | State::Read(from, ..) => Some(from),
            _ => None,
        };
        self.reset();
        self.state = State::Choosing(page, anchor);
        self.turn
    }

    pub fn release(
        &mut self,
        doc: u64,
        input: SelectionInput,
        mode: PreviewSelectionMode,
        extend: bool,
    ) -> Result<Option<PreviewSelectRequest>, String> {
        let State::Choosing(page, anchor) = self.state else {
            return Err(word("pdf-selection-required"));
        };
        let clicked = matches!(mode, PreviewSelectionMode::Word | PreviewSelectionMode::Line);
        let ((x, y), end, expected) = match input {
            SelectionInput::Transcript(chosen) => (chosen.from, chosen.to, Some(chosen.text)),
            SelectionInput::Drag(start, end) if clicked || start != end => (start, end, None),
            SelectionInput::Clear | SelectionInput::Drag(..) => {
                self.waiting = None;
                self.state = State::Clearing;
                return Ok(None);
            }
            SelectionInput::Unmapped => {
                self.waiting = None;
                let reason = word("pdf-selection-required");
                self.state = State::Refused(reason.clone());
                return Err(reason);
            }
        };
        let start = PreviewPoint { page, x, y };
        let from = if extend { anchor.unwrap_or(start) } else { start };
        let to = PreviewPoint {
            page,
            x: end.0,
            y: end.1,
        };
        self.state = State::Reading(from, to, mode, expected);
        Ok(Some(PreviewSelectRequest { doc, from, to, mode }))
    }

    pub fn press(&mut self, mut params: PreviewActRequest, origin: Origin) -> Outcome {
        let action = params.action;
        let selected = origin == Origin::Selection
            || matches!(
                action,
                Action::Copy
                    | Action::CopyWithCitation
                    | Action::Cite
                    | Action::Add
                    | Action::CiteSelection
                    | Action::Share
            );
        let needs = origin == Origin::Selection || matches!(action, Action::Copy | Action::CopyWithCitation);
        if selected && let State::Refused(reason) = &self.state {
            return Outcome::Say(reason.clone());
        }
        if (needs && !self.pending() && self.value().is_none()) || (action == Action::CiteThrough && self.blocked()) {
            return Outcome::Say(word("pdf-selection-required"));
        }
        if selected && self.pending() {
            // The field can belong to another page by the time the drag ends.
            params.pages = None;
        } else if selected && self.value().is_some() && !self.on_page(params.page.unwrap_or_default()) {
            // The field shows the page in view, which these two cite.
            if !matches!(action, Action::Cite | Action::Add) {
                params.pages = None;
            }
        }
        let intent = Intent {
            params,
            save: origin == Origin::SaveAs,
        };
        if selected && (self.pending() || matches!(self.state, State::Clearing)) {
            return if self.waiting.replace(intent).is_some() {
                Outcome::Say(word("pdf-last-action"))
            } else {
                Outcome::Wait
            };
        }
        if selected || action == Action::Resume {
            self.run(intent)
        } else {
            Outcome::Run(intent)
        }
    }

    fn run(&self, mut intent: Intent) -> Outcome {
        if let Some(value) = self.value() {
            if matches!(intent.params.action, Action::Copy | Action::CopyWithCitation) && value.text.trim().is_empty() {
                return Outcome::Say(word("pdf-no-words"));
            }
            intent.params.selection = Some(value.id);
        }
        Outcome::Run(intent)
    }

    pub fn finish(&mut self, turn: u64, reply: std::io::Result<Reply>) -> Outcome {
        if !self.current(turn) || !matches!(self.state, State::Reading(..) | State::Clearing) {
            return Outcome::Wait;
        }
        let waiting = self.waiting.take();
        self.state = match (&self.state, reply) {
            (State::Clearing, Ok(Reply::Empty {})) => State::Clear,
            (State::Reading(_, _, _, Some(expected)), Ok(Reply::Selection { value })) if expected != &value.text => {
                State::Refused(word("pdf-selection-required"))
            }
            (State::Reading(from, to, mode, _), Ok(Reply::Selection { value }))
                if !value.text.trim().is_empty()
                    || matches!(mode, PreviewSelectionMode::Region) && !value.rects_by_page.is_empty() =>
            {
                State::Read(*from, *to, value)
            }
            (_, Ok(Reply::Empty {} | Reply::Selection { .. })) => State::Refused(word("pdf-no-words")),
            (_, Ok(Reply::Failure { message, .. })) => State::Refused(message),
            (_, Err(error))
                if error
                    .get_ref()
                    .is_some_and(|cause| cause.is::<crate::engine::Refusal>()) =>
            {
                State::Refused(error.to_string())
            }
            _ => State::Refused(word("picker-native-request-failed")),
        };
        match &self.state {
            State::Refused(reason) => Outcome::Say(reason.clone()),
            _ => waiting.map_or(Outcome::Wait, |intent| self.run(intent)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::{ErrorCode, ErrorReason, picker::ShellError, preview::PreviewSelectionPage};

    fn press(state: &mut Passage, action: Action, origin: Origin, page: u32) -> Outcome {
        let mut request = PreviewActRequest::new(7, action);
        request.page = Some(page);
        request.pages = Some(PreviewPageField {
            text: "xvi".into(),
            filled: None,
        });
        state.press(request, origin)
    }

    fn release(state: &mut Passage) -> PreviewSelectRequest {
        state
            .release(
                7,
                SelectionInput::Drag((1, 2), (3, 4)),
                PreviewSelectionMode::Text,
                false,
            )
            .unwrap()
            .unwrap()
    }

    fn words(id: u64, text: &str) -> std::io::Result<Reply> {
        Ok(Reply::Selection {
            value: Selection {
                id,
                text: text.into(),
                pages: "41".into(),
                rects_by_page: vec![PreviewSelectionPage {
                    page: 1,
                    rects: vec![PreviewRect {
                        left: 1,
                        top: 2,
                        right: 3,
                        bottom: 4,
                    }],
                }],
            },
        })
    }

    fn transcript(bounds: Option<std::ops::Range<usize>>) -> SelectionInput {
        use ibis_engine::preview::{PageText, PreviewChar};
        let text = "ABCD\nΩ";
        let page = PageText {
            text: text.into(),
            chars: text
                .chars()
                .zip(0..)
                .map(|(_, index)| PreviewChar {
                    rect: (index < 4).then_some(PreviewRect {
                        left: index * 10,
                        right: index * 10 + 10,
                        top: 0,
                        bottom: 20,
                    }),
                    font_size: 12,
                })
                .collect(),
            runs: vec![],
        };
        SelectionInput::transcript(&page, bounds)
    }

    fn chosen() -> Passage {
        let mut state = Passage::default();
        let turn = state.begin(1);
        release(&mut state);
        state.finish(turn, words(3, "Map"));
        state
    }

    fn run(outcome: Outcome) -> Intent {
        let Outcome::Run(intent) = outcome else {
            panic!("expected one action")
        };
        intent
    }

    #[test]
    fn two_languages_waits_for_the_selected_words() {
        for action in [Action::UseOriginal, Action::CompareTranslation] {
            let mut state = Passage::default();
            let turn = state.begin(1);
            release(&mut state);
            assert!(matches!(press(&mut state, action, Origin::Selection, 1), Outcome::Wait));
            let Outcome::Run(intent) = state.finish(turn, words(23, "La mer")) else {
                panic!()
            };
            assert_eq!(intent.params.selection, Some(23));
            assert_eq!(intent.params.action, action);
            state.reset();
            assert!(matches!(
                press(&mut state, action, Origin::Selection, 1),
                Outcome::Say(_)
            ));
        }
    }

    #[test]
    fn an_unmapped_transcript_never_shares_the_file_or_the_previous_passage() {
        for bounds in [4..5, 5..6, 6..7] {
            let mut state = chosen();
            let turn = state.begin(1);
            assert!(matches!(
                press(&mut state, Action::Share, Origin::Bar, 1),
                Outcome::Wait
            ));
            assert!(
                state
                    .release(7, transcript(Some(bounds)), PreviewSelectionMode::Text, false)
                    .is_err()
            );
            assert!(matches!(state.finish(turn, Ok(Reply::Empty {})), Outcome::Wait));
            assert!(state.value().is_none());
            for origin in [Origin::Bar, Origin::SaveAs] {
                assert!(matches!(press(&mut state, Action::Share, origin, 1), Outcome::Say(_)));
            }
            let clear = state.begin(1);
            assert!(
                state
                    .release(7, transcript(None), PreviewSelectionMode::Text, false)
                    .unwrap()
                    .is_none()
            );
            state.finish(clear, Ok(Reply::Empty {}));
            assert!(
                run(press(&mut state, Action::Share, Origin::Bar, 1))
                    .params
                    .selection
                    .is_none()
            );
        }
    }

    #[test]
    fn transcript_commands_require_the_exact_selected_words_even_for_one_letter() {
        for (range, returned, accepted) in [(1..3, "BC", true), (1..3, "ABC", false), (2..3, "C", true)] {
            let mut state = chosen();
            let turn = state.begin(1);
            let request = state
                .release(7, transcript(Some(range.clone())), PreviewSelectionMode::Text, false)
                .unwrap()
                .unwrap();
            assert_eq!((request.from.x, request.to.x), (range.start as i32 * 10 + 5, 25));
            assert!(matches!(
                press(&mut state, Action::CopyWithCitation, Origin::Selection, 1),
                Outcome::Wait
            ));
            let outcome = state.finish(turn, words(5, returned));
            if accepted {
                assert_eq!(run(outcome).params.selection, Some(5));
                assert_eq!(state.value().unwrap().text, returned);
            } else {
                assert!(matches!(outcome, Outcome::Say(_)));
                assert!(state.value().is_none());
                assert!(matches!(
                    press(&mut state, Action::Share, Origin::Bar, 1),
                    Outcome::Say(_)
                ));
            }
        }
    }

    #[test]
    fn a_queued_quotation_asks_and_resumes_in_the_same_field_after_navigation() {
        let mut state = chosen();
        let turn = state.begin(2);
        release(&mut state);
        assert!(matches!(
            press(&mut state, Action::CopyWithCitation, Origin::Selection, 2),
            Outcome::Wait
        ));
        let mut reply = words(5, "East wind").unwrap();
        if let Reply::Selection { value } = &mut reply {
            value.rects_by_page[0].page = 2;
            value.pages.clear();
        }
        let asked = run(state.finish(turn, Ok(reply))).at_page(7).params;
        assert_eq!(
            (asked.action, asked.page, asked.selection),
            (Action::CopyWithCitation, Some(7), Some(5))
        );
        assert!(asked.pages.is_none());
        let answer = run(press(&mut state, Action::Resume, Origin::Bar, 7)).at_page(7).params;
        assert_eq!((answer.page, answer.selection), (asked.page, asked.selection));
        assert_eq!(answer.pages.unwrap().text, "xvi");
    }

    #[test]
    fn drag_and_read_wait_for_the_new_passage_once() {
        for (action, origin) in [
            (Action::Share, Origin::Bar),
            (Action::Share, Origin::SaveAs),
            (Action::Copy, Origin::Selection),
            (Action::CopyWithCitation, Origin::Selection),
            (Action::CiteSelection, Origin::Selection),
            (Action::Cite, Origin::Bar),
        ] {
            for during_drag in [true, false] {
                let mut state = chosen();
                let turn = state.begin(2);
                assert!(state.value().is_none());
                if !during_drag {
                    release(&mut state);
                }
                assert!(matches!(press(&mut state, action, origin, 2), Outcome::Wait));
                if during_drag {
                    release(&mut state);
                }
                let intent = run(state.finish(turn, words(4, "Tide")));
                assert_eq!((intent.params.action, intent.params.selection), (action, Some(4)));
                assert_eq!(intent.save, origin == Origin::SaveAs);
                assert!(matches!(state.finish(turn, words(5, "Late")), Outcome::Wait));
                assert_eq!(state.value().unwrap().text, "Tide");
            }
        }
    }

    #[test]
    fn navigation_keeps_the_drag_page_and_the_last_command() {
        let mut state = chosen();
        let turn = state.begin(3);
        assert!(matches!(
            press(&mut state, Action::Share, Origin::SaveAs, 3),
            Outcome::Wait
        ));
        assert!(!state.on_page(6));
        let request = release(&mut state);
        assert_eq!((request.from.page, request.to.page), (3, 3));
        assert!(
            matches!(press(&mut state, Action::CopyWithCitation,Origin::Selection,6),Outcome::Say(s) if s==word("pdf-last-action") && !s.is_empty())
        );
        assert!(!state.on_page(8));
        let intent = run(state.finish(turn, words(4, "Tide")));
        assert!(!intent.save);
        assert_eq!(intent.params.action, Action::CopyWithCitation);
        assert!(intent.params.pages.is_none());
        assert_eq!(intent.params.selection, Some(4));
        assert!(matches!(state.finish(turn, words(4, "Tide")), Outcome::Wait));
    }

    #[test]
    fn the_page_field_only_belongs_to_the_page_in_view() {
        let mut state = chosen();
        let page = run(press(&mut state, Action::Cite, Origin::Bar, 2)).params;
        assert_eq!(
            (page.action, page.selection, page.page),
            (Action::Cite, Some(3), Some(2))
        );
        assert_eq!(page.pages.unwrap().text, "xvi");
        for action in [Action::CiteSelection, Action::CopyWithCitation, Action::Share] {
            let selected = run(press(&mut state, action, Origin::Selection, 2)).params;
            assert_eq!((selected.action, selected.selection), (action, Some(3)));
            assert!(selected.pages.is_none());
        }
        // Only the explicit answer may supply a page for the passage that is out of view.
        let resumed = run(press(&mut state, Action::Resume, Origin::Bar, 2)).params;
        assert_eq!(resumed.selection, Some(3));
        assert_eq!(resumed.pages.unwrap().text, "xvi");
        let through = run(press(&mut state, Action::CiteThrough, Origin::Bar, 2));
        assert!(through.params.selection.is_none());
    }

    #[test]
    fn late_read_action_and_review_cannot_follow_a_new_selection() {
        let mut state = chosen();
        let review = state.turn;
        let first = state.begin(1);
        release(&mut state);
        press(&mut state, Action::Cite, Origin::Bar, 1);
        let next = state.begin(2);
        release(&mut state);
        press(&mut state, Action::Copy, Origin::Selection, 2);
        assert!(!state.current(review));
        assert!(matches!(state.finish(first, words(1, "Old")), Outcome::Wait));
        assert!(matches!(state.finish(first, Ok(Reply::Empty {})), Outcome::Wait));
        let intent = run(state.finish(next, words(2, "New")));
        assert_eq!((intent.params.action, intent.params.selection), (Action::Copy, Some(2)));
    }

    #[test]
    fn escape_click_and_close_discard_waiting_actions() {
        let mut state = chosen();
        let drag = state.begin(2);
        press(&mut state, Action::Share, Origin::Bar, 2);
        let escape = state.begin(2);
        assert!(!state.current(drag));
        assert!(
            state
                .release(7, SelectionInput::Clear, PreviewSelectionMode::Text, false)
                .unwrap()
                .is_none()
        );
        assert!(matches!(state.finish(escape, Ok(Reply::Empty {})), Outcome::Wait));
        assert!(
            run(press(&mut state, Action::Share, Origin::Bar, 2))
                .params
                .selection
                .is_none()
        );
        assert!(matches!(
            press(&mut state, Action::CiteSelection, Origin::Selection, 2),
            Outcome::Say(_)
        ));
        let point = || SelectionInput::Drag((5, 6), (5, 6));
        let word = state.begin(2);
        assert!(
            state
                .release(7, point(), PreviewSelectionMode::Word, false)
                .unwrap()
                .is_some()
        );
        press(&mut state, Action::Copy, Origin::Selection, 2);
        state.reset();
        assert!(matches!(state.finish(word, words(9, "Late")), Outcome::Wait));
        assert!(state.value().is_none());
        state.begin(2);
        press(&mut state, Action::Share, Origin::Bar, 2);
        assert!(
            state
                .release(7, point(), PreviewSelectionMode::Text, false)
                .unwrap()
                .is_none()
        );
        assert!(matches!(state.finish(state.turn, Ok(Reply::Empty {})), Outcome::Wait));
    }

    #[test]
    fn empty_and_replaced_are_refusals_until_an_explicit_clear() {
        let changed = word("reason-pdf-changed");
        let refusal = crate::engine::Refusal(ShellError {
            code: ErrorCode::SourceUnavailable,
            reason: Some(ErrorReason::PdfChanged),
            citation_error: None,
            text: changed.clone(),
        });
        for (reply, expected) in [
            (Ok(Reply::Empty {}), word("pdf-no-words")),
            (words(7, "  "), word("pdf-no-words")),
            (
                Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, refusal)),
                changed,
            ),
        ] {
            let mut state = chosen();
            let turn = state.begin(1);
            release(&mut state);
            press(&mut state, Action::Share, Origin::Bar, 1);
            assert!(!expected.is_empty());
            assert!(matches!(state.finish(turn,reply),Outcome::Say(reason) if reason == expected));
            for action in [Action::Share, Action::Copy, Action::CopyWithCitation, Action::Cite] {
                assert!(matches!(press(&mut state,action,Origin::Bar,1),Outcome::Say(reason) if reason == expected));
            }
        }
    }

    #[test]
    fn the_menu_accepts_a_pending_command_but_an_image_has_no_text_to_copy() {
        let mut state = Passage::default();
        let menu = |needs, cites| Command {
            action: Action::Copy,
            title: String::new(),
            needs,
            cites,
        };
        assert!(state.allows(&menu(Needs::Page, false), false));
        assert!(!state.allows(&menu(Needs::Selection, false), true));
        let turn = state.begin(1);
        assert!(!state.allows(&menu(Needs::Text, true), false));
        assert!(state.allows(&menu(Needs::Text, true), true));
        let area = SelectionInput::Drag((1, 2), (3, 4));
        assert!(
            state
                .release(7, area, PreviewSelectionMode::Region, false)
                .unwrap()
                .is_some()
        );
        assert!(state.allows(&menu(Needs::Selection, false), false));
        press(&mut state, Action::Copy, Origin::Bar, 1);
        assert!(matches!(state.finish(turn, words(5, "")), Outcome::Say(_)));
        assert!(!state.allows(&menu(Needs::Text, false), true));
        assert_eq!(
            run(press(&mut state, Action::Share, Origin::Bar, 1)).params.selection,
            Some(5)
        );
    }
}
