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
        question,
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

pub fn step(request: WelcomeRequest) -> WelcomeResult {
    use OnboardingMomentId::{Library, Style};
    use WelcomeAction as Action;
    let mut state = request.state.unwrap_or_else(|| start(false, true));
    let mut effect = WelcomeEffect::None;
    let moments = moments(Platform::HERE);
    let places = places(Platform::HERE);
    let current = moments
        .iter()
        .position(|m| m.id == state.moment)
        .expect("every moment is declared");
    let practice = !state.opening && moments[current].landed.is_some();
    let mut go = |target| {
        state.history.push(state.moment);
        state.moment = target;
        state.instruction = None;
    };
    match request.action {
        Action::Start { first_run, question } => state = start(first_run, question),
        Action::Question | Action::Skip if state.opening => state.question = true,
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
        Action::Next if state.opening => state.question = true,
        Action::Next if practice && !state.landed => effect = WelcomeEffect::Practice,
        Action::Next => {
            if let Some(next) = moments.get(current + 1) {
                go(next.id);
            } else if state.first_run {
                effect = WelcomeEffect::Finish;
            } else {
                effect = WelcomeEffect::Close;
            }
        }
        Action::Skip if practice && !state.landed => go(Library),
        Action::Opened if practice => state.instruction = Some(PracticeProgress::Typed),
        Action::Typed if practice => state.instruction = Some(PracticeProgress::Submitted),
        Action::CancelPractice => state.instruction = None,
        Action::Land { text, items } if practice => {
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
        Action::Style { output } if state.moment == Style => state.style = output,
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
    if state.opening || state.landed || !moments.iter().any(|m| m.id == state.moment && m.landed.is_some()) {
        state.instruction = None;
    } else {
        state.instruction.get_or_insert(PracticeProgress::Opened);
    }
    WelcomeResult { state, effect }
}
