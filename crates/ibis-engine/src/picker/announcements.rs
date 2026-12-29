//! Speech is a delta between replies. An intent can render several intermediate
//! screens, so advance this history only when returning a screen to the shell.
use super::*;

#[derive(Default)]
pub(super) struct Announcements {
    previous: Option<SpokenState>,
    notices: HashSet<u64>,
}

struct SpokenState {
    query: String,
    count: Option<String>,
    passages: usize,
    highlight: Option<ItemRef>,
    hint: Option<String>,
    citation: Vec<Reference>,
    preview: Option<String>,
    left_out: Option<String>,
    replaces: Option<String>,
    can_undo: bool,
    can_redo: bool,
}

struct Reference {
    item: ItemRef,
    occurrence: Option<u64>,
    title: String,
    added: bool,
}

#[derive(PartialEq, Eq)]
pub(super) enum Change {
    Refresh,
    Add,
    StartOver,
    Undo,
    Redo,
    Enter,
    Edit,
}

impl From<&PickerIntent> for Change {
    fn from(intent: &PickerIntent) -> Self {
        match intent {
            PickerIntent::Add { .. } => Self::Add,
            PickerIntent::StartOver => Self::StartOver,
            PickerIntent::Undo => Self::Undo,
            PickerIntent::Redo => Self::Redo,
            PickerIntent::Enter { .. } => Self::Enter,
            _ => Self::Edit,
        }
    }
}

impl Announcements {
    pub(super) fn update(&mut self, state: &mut PickerState, change: Change, language: Language) {
        let previous = self.previous.as_ref();
        let notice = state.screen.notice.as_ref().filter(|n| self.notices.insert(n.id));
        let mut citation = previous.map_or_else(Vec::new, |before| {
            before.citation_changes(state, &change, notice, language)
        });
        if let Some(line) = &state.screen.left_out
            && previous.and_then(|p| p.left_out.as_ref()) != Some(line)
        {
            citation.push(line.clone());
        }
        if let Some(line) = &state.screen.replaces
            && previous.and_then(|p| p.replaces.as_ref()) != Some(line)
            && let Some(preview) = &state.screen.preview
        {
            citation.push(format!("{line} {}", preview.text));
        }
        let spoken_hint = action_hint(state).or_else(|| state.reads_as.clone());
        let mut hint = spoken_hint.as_ref().filter(|text| {
            previous.and_then(|p| p.hint.as_ref()) != Some(text)
                && state.screen.notice.as_ref().is_none_or(|n| n.text != **text)
        });
        // A refused Return can be the only way to hear why nothing happened.
        if change == Change::Enter
            && state.deliver.is_none()
            && state.effect.is_none()
            && state.screen.enter_action.is_none()
            && notice.is_none()
            && hint.is_none()
        {
            hint = state
                .reads_as
                .as_ref()
                .or_else(|| state.screen.notice.as_ref().map(|n| &n.text))
                .or_else(|| state.screen.empty.as_ref().map(|empty| &empty.title));
        }
        let passages = state
            .screen
            .sections
            .iter()
            .filter(|s| s.kind == PickerSectionKind::Closest && s.word.is_none())
            .flat_map(|s| &s.rows)
            .filter(|row| row.sentence.is_some())
            .count();
        let results = results(
            previous,
            state,
            change == Change::Add && !citation.is_empty(),
            passages,
            language,
        );
        state.announcement =
            (!citation.is_empty() || notice.is_some() || hint.is_some() || results.is_some()).then(|| {
                PickerAnnouncement {
                    citation,
                    notice: notice.map(|n| n.text.clone()),
                    hint: hint.cloned(),
                    results,
                }
            });
        self.previous = Some(SpokenState {
            query: state.query.clone(),
            count: state.count_label.clone(),
            passages,
            highlight: state.highlight.clone(),
            hint: spoken_hint,
            citation: state
                .citation
                .iter()
                .map(|entry| Reference {
                    item: entry.row.id.clone(),
                    occurrence: entry.edit_target.occurrence,
                    title: entry.row.title.clone(),
                    added: entry.added,
                })
                .collect(),
            left_out: state.screen.left_out.clone(),
            replaces: state.screen.replaces.clone(),
            preview: state.screen.preview.as_ref().map(|p| p.text.clone()),
            can_undo: state.can_undo,
            can_redo: state.can_redo,
        });
    }
}

fn highlighted(state: &PickerState) -> Option<&PickerRow> {
    let id = state.highlight.as_ref()?;
    state
        .screen
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|row| &row.id == id)
}

/// An action among search results says what Return will do.
fn action_hint(state: &PickerState) -> Option<String> {
    if state.palette.is_some() || !matches!(state.screen.enter_action, Some(PickerEnterAction::RunPalette)) {
        return None;
    }
    let row = highlighted(state)?;
    let command = row.command?;
    let mut parts: Vec<_> = state.reads_as.iter().map(String::as_str).collect();
    if let Some(line) = &state.screen.lookup_line {
        let action = state.screen.actions.iter().find(|action| action.id == command)?;
        parts.extend([action.short_label.as_str(), line.as_str()]);
    } else {
        parts.push(&row.title);
    }
    Some(parts.join("\n"))
}

fn spoken_parts(row: &PickerRow) -> [&str; 3] {
    let author = row.authors.first().or(row.first_author.as_ref());
    [
        &row.title,
        author.map_or("", String::as_str),
        row.year.as_deref().unwrap_or(""),
    ]
}

fn results(
    previous: Option<&SpokenState>,
    state: &PickerState,
    added: bool,
    passages: usize,
    language: Language,
) -> Option<PickerResultAnnouncement> {
    let search =
        previous.is_none_or(|p| p.query != state.query || p.count != state.count_label || p.passages != passages);
    let moved = previous.and_then(|p| p.highlight.as_ref()) != state.highlight.as_ref();
    if !added && !moved && !search {
        return None;
    }
    // An add confirms the citation. Drop the pending search and, for Tab,
    // the new list that replaced it in the same turn.
    let mut count = state.count_label.clone().filter(|_| search && !added);
    if search
        && !added
        && passages > 0
        && let Some(line) = crate::catalogue::count_in(language, "search-similar-arrived", passages)
    {
        count = Some(match count {
            Some(label) => format!("{label}. {line}"),
            None => line,
        });
    }
    let selection = highlighted(state).filter(|row| !added && (row.command.is_none() || state.palette.is_some()));
    let selection = selection.map(|row| {
        let mut spoken: Vec<_> = spoken_parts(row).into_iter().filter(|s| !s.is_empty()).collect();
        if let Some(key) = &row.citation_key
            && !key.is_empty()
            && key != &row.title
            && state
                .screen
                .references()
                .any(|other| other.id != row.id && spoken_parts(other) == spoken_parts(row))
        {
            spoken.push(key);
        }
        if let Some(sentence) = &row.sentence {
            spoken.push(&sentence.place);
            spoken.extend(sentence.words.iter().map(|word| word.text.as_str()));
        }
        spoken.join(", ")
    });
    if previous.is_none() && count.is_none() && selection.is_none() {
        return None;
    }
    Some(PickerResultAnnouncement {
        count,
        selection,
        keep_count: !search && !added,
        delay_ms: if search { 500 } else { 120 },
    })
}

impl SpokenState {
    fn citation_changes(
        &self,
        state: &PickerState,
        change: &Change,
        notice: Option<&PickerNotice>,
        language: Language,
    ) -> Vec<String> {
        if *change == Change::Refresh {
            return Vec::new();
        }
        let before = self
            .citation
            .iter()
            .filter(|entry| entry.added || *change == Change::StartOver);
        let after = state.citation.iter().filter(|entry| entry.added);
        let old: HashSet<_> = before.clone().map(|entry| (&entry.item, entry.occurrence)).collect();
        let new: HashSet<_> = after
            .clone()
            .map(|entry| (&entry.row.id, entry.edit_target.occurrence))
            .collect();
        let mut messages = Vec::new();
        for entry in after.filter(|entry| !old.contains(&(&entry.row.id, entry.edit_target.occurrence))) {
            messages.push(format!(
                "{}, {}",
                entry.row.title,
                catalogue::say(language, "picker-native-cited", &[])
            ));
        }
        // The Undo notice names the removed reference itself.
        if !notice.is_some_and(|n| n.kind == PickerNoticeKind::Undo) {
            for entry in before.filter(|entry| !new.contains(&(&entry.item, entry.occurrence))) {
                messages.push(catalogue::say(language, "undo-removed", &[("reference", &entry.title)]));
            }
        }
        // Undoing or redoing an edit can change only the order or locator.
        let replay = (*change == Change::Undo && self.can_undo && !state.can_undo)
            || (*change == Change::Redo && self.can_redo && !state.can_redo);
        if replay
            && old == new
            && let Some(preview) = &state.screen.preview
            && !preview.text.is_empty()
            && self.preview.as_ref() != Some(&preview.text)
        {
            messages.push(preview.text.clone());
        }
        messages
    }
}

#[test]
fn spoken_editions_use_the_year_then_only_a_needed_key() {
    let (_dir, engine) = super::tests::two_books();
    let mut picker = super::tests::session(&engine, "pandoc");
    let find = |query: &str| serde_json::json!({"intent":"type","query":query});
    let bridges = super::tests::act(&mut picker, &engine, find("bridges"));
    let mut state = super::tests::act(&mut picker, &engine, find("lanterns"));
    let selected = |state: &PickerState| {
        results(None, state, false, 0, Language::English)
            .unwrap()
            .selection
            .unwrap()
    };
    assert_eq!(selected(&state), "Imaginary lanterns, Mira Vale, 2024");
    let mut other = state.screen.sections[0].rows[0].clone();
    other.id = bridges.highlight.unwrap();
    other.citation_key = Some("another".into());
    state.screen.sections[0].rows.push(other);
    assert_eq!(selected(&state), "Imaginary lanterns, Mira Vale, 2024, vale2024");
    state.screen.sections[0].rows[1].year = Some("2025".into());
    assert_eq!(selected(&state), "Imaginary lanterns, Mira Vale, 2024");
}
