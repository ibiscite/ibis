//! A window holds its place between turns. Only Done on the first run asks
//! the shell to save settings, separately from the practice connection.
use super::declaration::{Platform, moments, places};
use ibis_core::contract::settings::{
    OnboardingMomentId, OnboardingPlaceId, PracticeProgress, WelcomeAction, WelcomeCitation, WelcomeEffect,
    WelcomeRequest, WelcomeResult, WelcomeState,
};

fn start(first_run: bool, question: bool) -> WelcomeState {
    WelcomeState {
        first_run,
        opening: true,
        // The writing choices are ready immediately. Help can replay the
        // full story unless the shell asks to skip motion or narration.
        question: first_run || question,
        place: None,
        moment: OnboardingMomentId::Cite,
        history: Vec::new(),
        instruction: None,
        landed: false,
        practiced: false,
        cited: Vec::new(),
        output: "apa".into(),
        style: "apa".into(),
    }
}

fn go(state: &mut WelcomeState, target: OnboardingMomentId) {
    state.history.push(state.moment);
    state.moment = target;
    state.instruction = None;
}

pub fn step(request: WelcomeRequest) -> WelcomeResult {
    use OnboardingMomentId::{Library, Style};
    use WelcomeAction as Action;
    let mut state = request.state.unwrap_or_else(|| start(false, true));
    let mut effect = WelcomeEffect::None;
    let moments = moments(Platform::HERE);
    let places = places(Platform::HERE);
    let Some(current) = moments.iter().position(|m| m.id == state.moment) else {
        return WelcomeResult { state, effect };
    };
    let practice = !state.opening && moments[current].landed.is_some();
    let active = practice
        && matches!(
            state.instruction,
            Some(PracticeProgress::Typed | PracticeProgress::Submitted)
        );
    match request.action {
        Action::Start { first_run, question } => state = start(first_run, question),
        Action::Question | Action::Skip | Action::Next if state.opening => state.question = true,
        Action::Choose { place } if state.opening => {
            state.place = Some(place);
            state.opening = false;
            state.question = false;
            state.style.clear();
        }
        Action::Show { moment } => {
            state.opening = false;
            state.question = false;
            state.place.get_or_insert(OnboardingPlaceId::Word);
            state.moment = moment;
            state.instruction = None;
        }
        Action::Back if !state.opening => {
            state.instruction = None;
            if let Some(previous) = state.history.pop() {
                state.moment = previous;
            } else {
                state.opening = true;
                state.question = true;
            }
        }
        Action::Next if practice && !state.landed => effect = WelcomeEffect::Practice,
        Action::Next => {
            if let Some(next) = moments.get(current + 1) {
                go(&mut state, next.id);
            } else if state.first_run {
                effect = WelcomeEffect::Finish;
            } else {
                effect = WelcomeEffect::Close;
            }
        }
        Action::Skip if practice && (!state.landed || active) => go(&mut state, Library),
        Action::Opened if practice => state.instruction = Some(PracticeProgress::Typed),
        Action::Typed if practice => state.instruction = Some(PracticeProgress::Submitted),
        Action::CancelPractice => state.instruction = None,
        // Late answers after Escape, Skip or Next must never land in the next sentence.
        Action::Land { text, items } if active && !text.is_empty() => {
            state.instruction = None;
            state.cited.retain(|c| c.moment != state.moment);
            state.cited.push(WelcomeCitation {
                moment: state.moment,
                items,
                text,
                output: state.output.clone(),
            });
            state
                .cited
                .sort_by_key(|c| moments.iter().position(|m| m.id == c.moment));
        }
        Action::Style { output }
            if state.moment == Style
                && places
                    .iter()
                    .any(|p| Some(p.id) == state.place && p.styles.iter().any(|s| s.output == output)) =>
        {
            state.style = output
        }
        _ => {}
    }

    if let Some(place) = places.iter().find(|p| Some(p.id) == state.place) {
        if !place.styles.iter().any(|s| s.output == state.style) {
            state.style = place.output.into();
        }
        state.output = if state.moment == Style {
            state.style.clone()
        } else {
            place.output.into()
        };
    }
    let cited = |id| state.cited.iter().any(|c| c.moment == id);
    state.practiced = moments.iter().filter(|m| m.landed.is_some()).all(|m| cited(m.id));
    state.landed = !state.opening && cited(state.moment);
    if state.opening || !moments.iter().any(|m| m.id == state.moment && m.landed.is_some()) {
        state.instruction = None;
    } else if !state.landed {
        state.instruction.get_or_insert(PracticeProgress::Opened);
    }
    WelcomeResult { state, effect }
}

/// The navigation bar also depends on two live desktop facts.
pub struct Controls<'a> {
    pub skip: Option<&'a str>,
    pub next: &'a str,
    pub suggested: bool,
    pub instruction: String,
}

impl super::declaration::Declaration {
    pub fn welcome_controls(
        &self,
        state: &WelcomeState,
        library: bool,
        shortcut: Option<&str>,
    ) -> Option<Controls<'_>> {
        let text = |id| self.words[id].as_str();
        let moment = self.onboarding.moments.iter().find(|m| m.id == state.moment)?;
        let later = state.moment == OnboardingMomentId::Library && !library;
        let landed = moment.landed.as_ref().filter(|_| state.landed);
        let hint = moment
            .instructions
            .iter()
            .find(|hint| Some(hint.event) == state.instruction);
        let instruction = match hint {
            Some(hint) => match hint.key.as_deref().or(shortcut) {
                Some(key) => text(hint.title).replace("{IBIS_VALUE}", key),
                None => text(hint.without_shortcut.unwrap_or(hint.title)).to_owned(),
            },
            None => landed
                .and_then(|done| done.line)
                .map(text)
                .unwrap_or_default()
                .to_owned(),
        };
        Some(Controls {
            skip: moment.skip.filter(|_| state.instruction.is_some()).map(text),
            next: text(if later {
                moment.skip.unwrap_or(moment.next)
            } else {
                landed.map_or(moment.next, |done| done.next)
            }),
            suggested: !later,
            instruction,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use OnboardingMomentId::{Cite, Library, Page, Ready, Style};
    use OnboardingPlaceId::{Latex, Word};
    use WelcomeAction as Action;
    use WelcomeEffect as Effect;

    fn turn(state: &mut WelcomeState, action: Action) -> WelcomeEffect {
        let result = step(WelcomeRequest {
            action,
            state: Some(state.clone()),
        });
        *state = result.state;
        result.effect
    }

    fn land(text: &str) -> Action {
        Action::Land {
            items: vec![],
            text: text.into(),
        }
    }

    #[test]
    fn first_launch_starts_at_the_choices_and_help_can_replay_the_story() {
        for (first_run, question, immediate) in [
            (true, false, true),
            (true, true, true),
            (false, false, false),
            (false, true, true),
        ] {
            let mut state = start(false, false);
            let effect = turn(&mut state, Action::Start { first_run, question });
            assert_eq!(effect, Effect::None);
            assert!(state.opening);
            assert_eq!(state.question, immediate);
            assert!(state.cited.is_empty() && !state.practiced);
            if !immediate {
                turn(&mut state, Action::Skip);
            }
            turn(&mut state, Action::Choose { place: Word });
            assert_eq!(state.moment, Cite);
            assert!(!state.landed && !state.practiced);
            assert_eq!(turn(&mut state, Action::Next), Effect::Practice);
        }
    }

    #[test]
    fn skip_back_and_replay_keep_the_original_choices() {
        for first in [true, false] {
            let mut state = start(first, false);
            turn(&mut state, Action::Skip);
            assert!(state.opening && state.question);
            turn(&mut state, Action::Choose { place: Latex });
            assert_eq!(state.output, "cite");
            assert_eq!(turn(&mut state, Action::Next), Effect::Practice);
            turn(&mut state, Action::Opened);
            turn(&mut state, Action::Skip);
            turn(&mut state, land("late"));
            assert_eq!(state.moment, Library);
            turn(&mut state, Action::Next);
            assert_eq!(state.moment, Ready);
            turn(&mut state, Action::Back);
            turn(&mut state, Action::Back);
            assert_eq!(state.moment, Cite);
            assert!(!state.landed);
            turn(&mut state, Action::Opened);
            turn(&mut state, Action::CancelPractice);
            turn(&mut state, land("late"));
            assert!(state.cited.is_empty());
            assert_eq!(state.instruction, Some(PracticeProgress::Opened));
            turn(&mut state, Action::Opened);
            turn(&mut state, land("one"));
            turn(&mut state, Action::Next);
            turn(&mut state, land("duplicate"));
            assert_eq!(state.moment, Page);
            assert!(!state.landed);
            turn(&mut state, Action::Skip);
            turn(&mut state, Action::Next);
            assert_eq!(
                turn(&mut state, Action::Next),
                if first { Effect::Finish } else { Effect::Close }
            );
            assert!(!state.practiced);
            assert_eq!(state.cited.len(), 1);
        }
    }

    #[test]
    fn both_sentences_survive_a_new_place_and_use_its_output() {
        let mut state = start(true, true);
        turn(&mut state, Action::Choose { place: Word });
        for text in ["first", "second"] {
            turn(&mut state, Action::Opened);
            assert_eq!(state.instruction, Some(PracticeProgress::Typed));
            turn(&mut state, Action::Typed);
            assert_eq!(state.instruction, Some(PracticeProgress::Submitted));
            turn(&mut state, land(text));
            assert!(state.landed);
            turn(&mut state, Action::Next);
        }
        assert!(state.practiced);
        assert_eq!(state.moment, Style);
        turn(&mut state, Action::Style { output: "ieee".into() });
        assert_eq!(state.output, "ieee");
        for _ in 0..3 {
            turn(&mut state, Action::Back);
        }
        assert!(state.opening && state.question);
        turn(&mut state, Action::Choose { place: Latex });
        assert_eq!(state.output, "cite");
        assert_eq!(state.style, "cite");
        assert_eq!(state.cited[0].output, "apa");
        turn(&mut state, Action::Opened);
        turn(&mut state, land("new first"));
        turn(&mut state, land("duplicate"));
        assert_eq!(state.cited.len(), 2);
        assert_eq!(state.cited[0].text, "new first");
        assert_eq!(state.cited[0].output, "cite");
        assert_eq!(state.cited[1].text, "second");
        for _ in 0..4 {
            assert_eq!(turn(&mut state, Action::Next), Effect::None);
        }
        assert_eq!(turn(&mut state, Action::Next), Effect::Finish);
        assert!(state.practiced);
    }
}
